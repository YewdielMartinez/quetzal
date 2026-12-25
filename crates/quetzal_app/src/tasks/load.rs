//! The task views' data, read from the vault's index. Runs off the UI thread (boards are read
//! from disk).

use std::path::{Path, PathBuf};

use eco_tasks::{Board, Problem};
use quetzal_vault::{NoteKind, RootKind, Vault};

use super::model::{self, Item, Scope, PERSONAL};
use crate::settings::same_folder;

/// A board file.
#[derive(Debug, Clone)]
pub struct BoardFile {
    pub scope: String,
    pub path: PathBuf,
    pub board: Board,
}

#[derive(Debug, Default)]
pub struct Data {
    /// Personal first, then each project.
    pub scopes: Vec<Scope>,
    pub items: Vec<Item>,
    pub boards: Vec<BoardFile>,
    /// Titles of the plans, to link one.
    pub plans: Vec<String>,
    /// Task files that cannot be used.
    pub problems: Vec<Problem>,
}

impl Data {
    pub fn scope(&self, key: &str) -> Option<&Scope> {
        self.scopes.iter().find(|s| s.key == key)
    }

    /// The board file of a scope: its `Tablero`, else the first by path.
    pub fn board_of(&self, scope: &str) -> Option<&BoardFile> {
        let own = |b: &&BoardFile| b.scope == scope;
        self.boards
            .iter()
            .filter(own)
            .find(|b| b.path.file_stem().is_some_and(|s| s == "Tablero"))
            .or_else(|| self.boards.iter().find(own))
    }

    pub fn item(&self, dir: &Path, id: &eco_tasks::TaskId) -> Option<&Item> {
        self.items
            .iter()
            .find(|i| &i.task.id == id && same_folder(i.dir(), dir))
    }
}

pub fn scope_key(project: &Path) -> String {
    project
        .components()
        .collect::<PathBuf>()
        .to_string_lossy()
        .to_lowercase()
}

fn project_scope(name: &str, project: &Path) -> Scope {
    Scope {
        key: scope_key(project),
        name: name.to_string(),
        project: Some(project.to_path_buf()),
        dir: project.join(".selachi").join("notes").join("tareas"),
    }
}

/// An attachment of a task is never a task or a board, whatever it says.
fn attached(rel: &str) -> bool {
    rel.split('/').any(|p| p.eq_ignore_ascii_case("adjuntos"))
}

pub fn load(vault: &Vault, vault_dir: &Path) -> Data {
    let mut data = Data {
        scopes: vec![Scope {
            key: PERSONAL.into(),
            name: "Personal".into(),
            project: None,
            dir: vault_dir.join("Tareas"),
        }],
        ..Data::default()
    };
    for (index, root) in vault.roots().iter().enumerate() {
        let (RootKind::SelachiProject { name } | RootKind::ProjectDocs { name, .. }) = &root.kind
        else {
            continue;
        };
        let Some(project) = vault.project_folder(index) else {
            continue;
        };
        let scope = project_scope(name, project);
        if data.scope(&scope.key).is_none() {
            data.scopes.push(scope);
        }
    }
    let key_of = |root: usize| {
        vault
            .project_folder(root)
            .map_or_else(|| PERSONAL.to_string(), scope_key)
    };
    for note in vault.notes() {
        match note.kind {
            NoteKind::Task if !attached(&note.rel_path) => {
                if let Some(task) = note.task() {
                    data.items.push(Item::new(key_of(note.root), task.clone()));
                }
            }
            NoteKind::Plan => data.plans.push(note.title().to_string()),
            NoteKind::Board if !attached(&note.rel_path) => {
                let Ok(board) = Board::read(note.path()) else {
                    continue;
                };
                let mut scope = key_of(note.root);
                // A board of the vault may be about one project.
                if scope == PERSONAL {
                    if let Some(wanted) = &board.filter.project {
                        let found = data.scopes.iter().find(|s| {
                            s.project.as_deref().is_some_and(|p| {
                                s.name.eq_ignore_ascii_case(wanted)
                                    || project_id(p).as_deref() == Some(wanted)
                            })
                        });
                        if let Some(found) = found {
                            scope = found.key.clone();
                        }
                    }
                }
                data.boards.push(BoardFile {
                    scope,
                    path: note.path().to_path_buf(),
                    board,
                });
            }
            _ => {}
        }
    }
    model::mark_blocked(&mut data.items);
    data.plans.sort();
    data.plans.dedup();
    let in_tasks = |p: &Path| {
        p.parent()
            .and_then(Path::file_name)
            .is_some_and(|d| d.eq_ignore_ascii_case("tareas"))
    };
    data.problems = vault
        .problems()
        .into_iter()
        .filter(|p| in_tasks(&p.path))
        .collect();
    data
}

pub fn project_id(project: &Path) -> Option<String> {
    let file = eco_project::read(project).ok().flatten()?;
    Some(file.id.as_str().to_string())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use quetzal_vault::Root;

    pub(crate) fn write(path: PathBuf, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    pub(crate) fn task_text(n: u32, status: &str, extra: &str) -> String {
        format!("---\ntype: task\nid: t-{n:06}\nstatus: {status}\norder: {n}\n{extra}---\ncuerpo\n")
    }

    #[test]
    fn tasks_boards_and_problems_by_scope() {
        let dir = tempfile::tempdir().unwrap();
        let (vault, project) = (dir.path().join("vault"), dir.path().join("demo"));
        let notes = project.join(".selachi/notes");
        write(vault.join("Tareas/Mia.md"), &task_text(1, "todo", ""));
        write(notes.join("tareas/Suya.md"), &task_text(2, "todo", ""));
        write(
            notes.join("tareas/adjuntos/t-000002/Falsa.md"),
            &task_text(3, "todo", ""),
        );
        write(notes.join("tareas/Rota.md"), "---\ntype: task\n---\n");
        write(
            vault.join("De demo.md"),
            "---\ntype: board\nproject: DEMO\n---\n",
        );
        write(
            notes.join("tareas/Tablero.md"),
            "---\ntype: board\non-finish: done\n---\n",
        );
        let vault_index = Vault::open(vec![
            Root::new(&vault, RootKind::Vault),
            Root::new(
                &notes,
                RootKind::SelachiProject {
                    name: "demo".into(),
                },
            ),
        ])
        .unwrap();
        let data = load(&vault_index, &vault);
        let key = scope_key(&project);
        assert_eq!(data.scopes.len(), 2);
        assert_eq!(data.items.len(), 2);
        assert!(data.items.iter().any(|i| i.scope == PERSONAL));
        assert!(data.items.iter().any(|i| i.scope == key));
        assert_eq!(data.boards.iter().filter(|b| b.scope == key).count(), 2);
        let board = &data.board_of(&key).unwrap().board;
        assert_eq!(board.on_finish, eco_tasks::OnFinish::Done);
        assert!(data.board_of(PERSONAL).is_none());
        assert_eq!(data.problems.len(), 1);
    }
}
