//! What "Convertir en tareas" reads from the index: where the tasks can go and which pieces are
//! tasks already. Off the UI thread.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use eco_link::LinkUri;
use eco_tasks::Task;
use quetzal_vault::{LinkTarget, RootKind, Vault};

use super::{Dest, Status};
use crate::canvas::convert::Piece;

/// What the index says of one piece.
pub(super) struct Known {
    pub status: Status,
    /// The task it is: its id and folder.
    pub task: Option<(String, PathBuf)>,
    /// The element's link may be replaced by the task's.
    pub free: bool,
}

/// What the preview needs from the index; read off the UI thread.
pub(super) struct Read {
    pub dests: Vec<Dest>,
    pub dest: usize,
    pub known: Vec<Known>,
}

fn fold(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

fn board_link(vault: &Vault, board: &Path, from_root: usize) -> Option<String> {
    let root = vault
        .board_at(board)
        .map(|b| b.root)
        .or_else(|| vault.root_of(board))?;
    let relative = board.strip_prefix(&vault.roots()[root].path).ok()?;
    let parts: Vec<_> = relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect();
    let link = LinkUri::QuetzalCanvas {
        path: parts.join("/"),
    }
    .to_string();
    let leads = |link: &str| vault.board_links_target(link, from_root);
    if leads(&link) == LinkTarget::File(board.to_path_buf()) {
        return Some(link);
    }
    // Another board has the same path where the task lives: say whose this one is.
    match &vault.roots()[root].kind {
        RootKind::SelachiProject { name } | RootKind::ProjectDocs { name, .. } => {
            let encoded = LinkUri::QuetzalSearch {
                query: name.clone(),
            }
            .to_string();
            let value = encoded.split_once("q=")?.1;
            Some(format!("{link}?project={value}"))
        }
        _ => Some(link),
    }
}

pub(super) fn dests(vault: &Vault, vault_dir: &Path, board: &Path) -> (Vec<Dest>, usize) {
    let columns = |root: usize| -> Vec<(String, String)> {
        let columns = vault.task_board(root).columns;
        columns.into_iter().map(|c| (c.id, c.title)).collect()
    };
    let mut out = vec![Dest {
        name: "Personal".into(),
        project: None,
        dir: vault_dir.join("Tareas"),
        columns: columns(0),
        back: board_link(vault, board, 0),
    }];
    let home = vault
        .root_of(board)
        .and_then(|root| vault.project_folder(root));
    let mut chosen = 0;
    for (index, root) in vault.roots().iter().enumerate() {
        let RootKind::SelachiProject { name } = &root.kind else {
            continue;
        };
        let Some(project) = vault.project_folder(index) else {
            continue;
        };
        if home.is_some_and(|h| crate::settings::same_folder(h, project)) {
            chosen = out.len();
        }
        out.push(Dest {
            name: name.clone(),
            project: Some(project.to_path_buf()),
            dir: project.join(".selachi").join("notes").join("tareas"),
            columns: columns(index),
            back: board_link(vault, board, index),
        });
    }
    (out, chosen)
}

pub(super) fn known(vault: &Vault, board: &Path, pieces: &[Piece]) -> Vec<Known> {
    let root = vault.root_of(board).unwrap_or(0);
    let folder_of = |task: &Task| {
        task.path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_default()
    };
    // The tasks that link back to this board, by title.
    let mut back: HashMap<String, (String, PathBuf)> = HashMap::new();
    for note in vault.notes() {
        let Some(task) = note.task() else {
            continue;
        };
        let here = task.links.iter().any(
            |l| matches!(vault.board_links_target(l, note.root), LinkTarget::File(p) if p == board),
        );
        if here {
            back.entry(fold(&task.title))
                .or_insert_with(|| (task.id.to_string(), folder_of(task)));
        }
    }
    pieces
        .iter()
        .enumerate()
        .map(|(index, piece)| {
            let mut free = piece.link.is_none();
            let mut linked = None;
            if let Some(link) = &piece.link {
                match vault.board_links_target(link, root) {
                    LinkTarget::Note(id) => {
                        linked = vault
                            .get(&id)
                            .and_then(|n| n.task())
                            .map(|t| (t.id.to_string(), folder_of(t)));
                    }
                    // Its task was deleted.
                    _ => free = link.trim().starts_with("quetzal://task/"),
                }
            }
            let title = fold(&piece.title);
            let same = back.get(&title).cloned();
            // The element's task is the first line's, unless another line carries its name.
            let linked = linked.filter(|task| {
                !piece.listed
                    || (index == 0 || pieces[index - 1].element != piece.element)
                        && !pieces.iter().any(|other| {
                            other.element == piece.element
                                && other.title != piece.title
                                && back.get(&fold(&other.title)) == Some(task)
                        })
            });
            let (status, task) = match (linked, same) {
                (Some(task), _) => (Status::Created, Some(task)),
                (None, Some(task)) if piece.listed || !free => (Status::Created, Some(task)),
                (None, Some(_)) => (Status::Similar, None),
                (None, None) => (Status::New, None),
            };
            Known { status, task, free }
        })
        .collect()
}
