//! What a live card shows for its target, read from the index.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use eco_link::LinkUri;

use crate::links::{LinkKind, LinkTarget};
use crate::model::{NoteId, NoteKind, RootKind};
use crate::vault::Vault;

/// The task board of each project folder (`None`: the personal vault), read once.
type Boards = HashMap<Option<PathBuf>, eco_tasks::Board>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardKind {
    Note,
    Task,
    Plan,
    Document,
    /// A whiteboard.
    Board,
    Table,
    Chat,
    /// Any other file of the vault.
    File,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardInfo {
    pub kind: CardKind,
    pub title: String,
    /// The column of a task, as its board titles it.
    pub status: Option<String>,
    /// What a double click opens.
    pub target: LinkTarget,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Card {
    Found(CardInfo),
    /// "No encontrado".
    Missing,
}

impl Vault {
    /// The card for a `link` (see [`boards`](crate::BoardRecord)) written in a board of root
    /// `from_root`. Dronte tables and Selachi chats cannot be checked: they are always found.
    pub fn card(&self, link: &str, from_root: Option<usize>) -> Card {
        self.card_with(link, from_root, &mut HashMap::new())
    }

    /// [`Vault::card`] for many links at once: each task board is read once. It reads files, so
    /// call it off the UI thread.
    pub fn cards(&self, links: &[String], from_root: Option<usize>) -> Vec<Card> {
        let mut boards = HashMap::new();
        links
            .iter()
            .map(|link| self.card_with(link, from_root, &mut boards))
            .collect()
    }

    fn card_with(&self, link: &str, from_root: Option<usize>, boards: &mut Boards) -> Card {
        let root = from_root.unwrap_or(0);
        let target = self.resolve_at(root, None, LinkKind::Enlaza, link);
        let found = match &target {
            LinkTarget::Note(id) => self.get(id).map(|note| {
                let kind = match note.kind {
                    NoteKind::Task => CardKind::Task,
                    NoteKind::Plan => CardKind::Plan,
                    NoteKind::Document => CardKind::Document,
                    _ => CardKind::Note,
                };
                let status = note.task().map(|task| {
                    let board = boards
                        .entry(self.project_folder(note.root).map(Path::to_path_buf))
                        .or_insert_with(|| self.task_board(note.root));
                    let column = board.column_of(&task.status);
                    column.map_or_else(|| task.status.clone(), |c| c.title.clone())
                });
                (kind, note.title().to_string(), status)
            }),
            LinkTarget::File(path) => Some(match self.board_at(path) {
                Some(board) => (CardKind::Board, board.title().to_string(), None),
                None => {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    (CardKind::File, name.into_owned(), None)
                }
            }),
            LinkTarget::Uri(uri) => {
                let title = uri.trim_end_matches('/').rsplit('/').next();
                let kind = match uri.parse::<LinkUri>() {
                    Ok(LinkUri::DronteTable { .. } | LinkUri::DronteQuery { .. }) => {
                        Some(CardKind::Table)
                    }
                    Ok(LinkUri::SelachiChat { .. }) => Some(CardKind::Chat),
                    _ => None,
                };
                kind.map(|k| (k, title.unwrap_or_default().to_string(), None))
            }
            LinkTarget::Missing => None,
        };
        found.map_or(Card::Missing, |(kind, title, status)| {
            Card::Found(CardInfo {
                kind,
                title,
                status,
                target,
            })
        })
    }

    /// The task board that applies to the tasks of `root`, as the app shows them: the one of the
    /// same project (a board of the vault may name a project), `Tablero` first.
    pub fn task_board(&self, root: usize) -> eco_tasks::Board {
        let project = self.project_folder(root);
        let named = |wanted: &str| {
            project.is_some_and(|folder| {
                let by_name = self.roots().iter().any(|r| match &r.kind {
                    RootKind::SelachiProject { name } | RootKind::ProjectDocs { name, .. } => {
                        name.eq_ignore_ascii_case(wanted)
                            && self
                                .roots()
                                .iter()
                                .position(|o| o == r)
                                .is_some_and(|i| self.project_folder(i) == Some(folder))
                    }
                    _ => false,
                });
                by_name
                    || eco_project::read(folder)
                        .ok()
                        .flatten()
                        .is_some_and(|f| f.id.as_str() == wanted)
            })
        };
        let mut found: Vec<(bool, &Path, eco_tasks::Board)> = self
            .notes()
            .filter(|n| n.kind == NoteKind::Board)
            .filter(|n| {
                !n.rel_path
                    .split('/')
                    .any(|p| p.eq_ignore_ascii_case("adjuntos"))
            })
            .filter_map(|n| {
                let board = eco_tasks::Board::read(n.path()).ok()?;
                let own = self.project_folder(n.root);
                let about = own.is_none() && board.filter.project.as_deref().is_some_and(named);
                let applies = match &board.filter.project {
                    Some(_) if own.is_none() && project.is_none() => true,
                    Some(_) if own.is_none() => about,
                    _ => own == project,
                };
                let plain = n.path().file_stem().is_none_or(|s| s != "Tablero");
                applies.then(|| (plain, n.path(), board))
            })
            .collect();
        found.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
        found.into_iter().next().map(|f| f.2).unwrap_or_default()
    }

    /// The `link` of a card on a board of root `from_root`: [`Vault::card_link`] when it leads
    /// back to the note from there, else its `[[name]]`.
    pub fn card_link_from(&self, id: &NoteId, from_root: Option<usize>) -> Option<String> {
        let root = from_root.unwrap_or(0);
        let link = self.card_link(id)?;
        if self.board_links_target(&link, root) == LinkTarget::Note(id.clone()) {
            return Some(link);
        }
        self.link_text_in(root, id)
    }

    /// Where a `link` written in a board of root `root` leads.
    pub fn board_links_target(&self, link: &str, root: usize) -> LinkTarget {
        self.resolve_at(root, None, LinkKind::Enlaza, link)
    }

    /// The `link` of a new card for a note, task, plan or document.
    pub fn card_link(&self, id: &NoteId) -> Option<String> {
        let note = self.get(id)?;
        let uri = match note.task() {
            Some(task) => LinkUri::QuetzalTask {
                id: task.id.as_str().to_string(),
            },
            None => LinkUri::QuetzalNote {
                path: note.rel_path.clone(),
            },
        };
        Some(uri.to_string())
    }
}
