//! The file tree: one group per root, folders first. A project's documentation is shown inside
//! its group, and its task files under "Tareas". Pure data, built off the UI thread.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use quetzal_vault::{NoteId, NoteKind, RootKind, Vault};

use crate::roots;
use crate::settings::same_folder;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootInfo {
    pub label: String,
    pub path: PathBuf,
    pub kind: RootKind,
    pub read_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileRef {
    Note {
        id: NoteId,
        kind: NoteKind,
        text: bool,
    },
    Attachment(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub root: usize,
    pub rel_path: String,
    pub label: String,
    pub file: FileRef,
    /// A task, a board or a task's attachment: shown only if the user asks for them.
    pub task_file: bool,
}

/// Folders with a meaning of their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    /// "Documentación".
    Docs,
    /// "Tareas".
    Tasks,
}

const DOCS_LABEL: &str = "Documentación";
const TASKS_LABEL: &str = "Tareas";

/// Whether a file belongs to the task views: a task, a board, or anything under the
/// `adjuntos` folder of a tasks folder.
pub fn is_task_file(kind: Option<NoteKind>, rel_path: &str) -> bool {
    let parts: Vec<&str> = rel_path.split('/').collect();
    matches!(kind, Some(NoteKind::Task | NoteKind::Board))
        || parts[..parts.len() - 1].windows(2).any(|pair| {
            pair[0].eq_ignore_ascii_case(TASKS_LABEL) && pair[1].eq_ignore_ascii_case("adjuntos")
        })
}

#[derive(Debug, Clone, Default)]
struct Folder {
    folders: BTreeMap<(String, String), Folder>,
    files: Vec<Entry>,
    /// The root and folder behind it, which "Nueva nota" uses.
    root: usize,
    real: String,
    section: Option<Section>,
}

impl Folder {
    fn visible(&self, task_files: bool) -> bool {
        task_files
            || self.files.iter().any(|e| !e.task_file)
            || self.folders.values().any(|f| f.visible(task_files))
    }

    fn child(&mut self, label: &str, root: usize, real: String) -> &mut Folder {
        self.folders
            .entry((label.to_lowercase(), label.to_string()))
            .or_insert_with(|| Folder {
                root,
                real,
                ..Folder::default()
            })
    }
}

/// The group of the project that a documentation root belongs to.
fn project_group(roots: &[RootInfo], docs: &Path) -> Option<usize> {
    roots.iter().position(|r| {
        matches!(r.kind, RootKind::SelachiProject { .. })
            && r.path
                .parent()
                .and_then(Path::parent)
                .is_some_and(|project| same_folder(project, docs))
    })
}

#[derive(Debug, Clone, Default)]
pub struct Tree {
    pub roots: Vec<RootInfo>,
    contents: Vec<Folder>,
    /// Roots shown inside another group.
    nested: Vec<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowKind {
    Root,
    Folder,
    File(FileRef),
}

/// One visible line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// Stable across restarts: `<root path>|<relative path>`.
    pub key: String,
    pub root: usize,
    pub depth: usize,
    pub label: String,
    /// Folder of the row relative to its root, `""` for the root itself.
    pub folder: String,
    pub open: bool,
    pub kind: RowKind,
    pub section: Option<Section>,
}

impl Tree {
    pub fn new(roots: Vec<RootInfo>, entries: Vec<Entry>) -> Self {
        let mut contents = vec![Folder::default(); roots.len()];
        let groups: Vec<Option<usize>> = roots
            .iter()
            .map(|r| match r.kind {
                RootKind::ProjectDocs { .. } => project_group(&roots, &r.path),
                _ => None,
            })
            .collect();
        for entry in entries {
            let Some(info) = roots.get(entry.root) else {
                continue;
            };
            let parts: Vec<&str> = entry.rel_path.split('/').collect();
            let folders = &parts[..parts.len() - 1];
            let group = groups[entry.root];
            let mut folder = &mut contents[group.unwrap_or(entry.root)];
            if group.is_some() {
                folder = folder.child(DOCS_LABEL, entry.root, "docs".into());
                folder.section = Some(Section::Docs);
            }
            for (depth, part) in folders.iter().enumerate() {
                // "Documentación" already stands for `docs`.
                if group.is_some() && depth == 0 && part.eq_ignore_ascii_case("docs") {
                    continue;
                }
                let tasks = depth == 0
                    && matches!(info.kind, RootKind::Vault | RootKind::SelachiProject { .. })
                    && part.eq_ignore_ascii_case(TASKS_LABEL);
                let label = if tasks { TASKS_LABEL } else { part };
                folder = folder.child(label, entry.root, folders[..=depth].join("/"));
                if tasks {
                    folder.section = Some(Section::Tasks);
                }
            }
            folder.files.push(entry);
        }
        contents.iter_mut().for_each(sort);
        let nested = groups.iter().map(Option::is_some).collect();
        Self {
            roots,
            contents,
            nested,
        }
    }

    pub fn from_vault(vault: &Vault) -> Self {
        let infos = vault
            .roots()
            .iter()
            .map(|r| RootInfo {
                label: roots::label(r),
                path: r.path.clone(),
                kind: r.kind.clone(),
                read_only: r.read_only,
            })
            .collect();
        let notes = vault.notes().map(|n| Entry {
            root: n.root,
            rel_path: n.rel_path.clone(),
            label: n.title().to_string(),
            task_file: is_task_file(Some(n.kind), &n.rel_path),
            file: FileRef::Note {
                id: n.id.clone(),
                kind: n.kind,
                text: n.rel_path.to_ascii_lowercase().ends_with(".txt"),
            },
        });
        let attachments = vault.attachments().map(|a| Entry {
            root: a.root,
            rel_path: a.rel_path.clone(),
            label: a
                .rel_path
                .rsplit('/')
                .next()
                .unwrap_or(&a.rel_path)
                .to_string(),
            file: FileRef::Attachment(a.path.clone()),
            task_file: is_task_file(None, &a.rel_path),
        });
        Self::new(infos, notes.chain(attachments).collect())
    }

    /// The visible rows given the collapsed keys. Without `task_files`, those and the folders
    /// that hold nothing else are left out.
    pub fn rows(&self, collapsed: &HashSet<String>, task_files: bool) -> Vec<Row> {
        let mut rows = Vec::new();
        for (index, (root, folder)) in self.roots.iter().zip(&self.contents).enumerate() {
            if self.nested[index] {
                continue;
            }
            let key = format!("{}|", root.path.display());
            let open = !collapsed.contains(&key);
            rows.push(Row {
                key,
                root: index,
                depth: 0,
                label: root.label.clone(),
                folder: String::new(),
                open,
                kind: RowKind::Root,
                section: None,
            });
            if open {
                self.push(&mut rows, index, folder, "", 1, (collapsed, task_files));
            }
        }
        rows
    }

    fn push(
        &self,
        rows: &mut Vec<Row>,
        group: usize,
        folder: &Folder,
        shown: &str,
        depth: usize,
        filter: (&HashSet<String>, bool),
    ) {
        let (collapsed, task_files) = filter;
        for ((_, name), child) in &folder.folders {
            if !child.visible(task_files) {
                continue;
            }
            let path = if shown.is_empty() {
                name.clone()
            } else {
                format!("{shown}/{name}")
            };
            let key = format!("{}|{path}", self.roots[group].path.display());
            let open = !collapsed.contains(&key);
            rows.push(Row {
                key,
                root: child.root,
                depth,
                label: name.clone(),
                folder: child.real.clone(),
                open,
                kind: RowKind::Folder,
                section: child.section,
            });
            if open {
                self.push(rows, group, child, &path, depth + 1, filter);
            }
        }
        for entry in folder.files.iter().filter(|e| task_files || !e.task_file) {
            let folder = entry.rel_path.rsplit_once('/').map_or("", |(dir, _)| dir);
            rows.push(Row {
                key: format!(
                    "{}|{}",
                    self.roots[entry.root].path.display(),
                    entry.rel_path
                ),
                root: entry.root,
                depth,
                label: entry.label.clone(),
                folder: folder.to_string(),
                open: false,
                kind: RowKind::File(entry.file.clone()),
                section: None,
            });
        }
    }
}

fn sort(folder: &mut Folder) {
    folder
        .files
        .sort_by_cached_key(|e| (e.label.to_lowercase(), e.rel_path.clone()));
    folder.folders.values_mut().for_each(sort);
}

#[cfg(test)]
mod tests {
    use super::*;
    use quetzal_vault::Root;

    #[test]
    fn groups_folders_first_and_collapses() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("v");
        let other = dir.path().join("o");
        std::fs::create_dir_all(vault.join("sub")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(vault.join("b.md"), "").unwrap();
        std::fs::write(vault.join("A.md"), "").unwrap();
        std::fs::write(vault.join("sub/c.md"), "").unwrap();
        std::fs::write(vault.join("pic.png"), "").unwrap();
        let index = Vault::open(vec![
            Root::new(&vault, RootKind::Vault),
            Root::new(&other, RootKind::Manual).read_only(),
        ])
        .unwrap();
        let tree = Tree::from_vault(&index);
        let labels = |rows: &[Row]| {
            rows.iter()
                .map(|r| format!("{}{}", "-".repeat(r.depth), r.label))
                .collect::<Vec<_>>()
        };
        let rows = tree.rows(&HashSet::new(), true);
        assert_eq!(
            labels(&rows),
            ["Bóveda", "-sub", "--c", "-A", "-b", "-pic.png", "o"]
        );
        assert!(tree.roots[1].read_only);
        let collapsed = HashSet::from([rows[1].key.clone()]);
        assert_eq!(tree.rows(&collapsed, true).len(), 6);
        let collapsed = HashSet::from([rows[0].key.clone()]);
        assert_eq!(labels(&tree.rows(&collapsed, true)), ["Bóveda", "o"]);
    }

    #[test]
    fn documentation_and_tasks_are_grouped_under_their_project() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("p");
        for rel in [
            ".selachi/notes/idea.md",
            ".selachi/notes/tareas/Uno.md",
            "README.md",
            "docs/plans/a.md",
            "docs/guia.md",
        ] {
            let path = project.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "x").unwrap();
        }
        let index = Vault::open(vec![
            Root::new(
                project.join(".selachi/notes"),
                RootKind::SelachiProject { name: "p".into() },
            ),
            Root::project_docs(&project, "p", Vec::new()),
        ])
        .unwrap();
        let tree = Tree::from_vault(&index);
        let rows = tree.rows(&HashSet::new(), true);
        let labels: Vec<String> = rows
            .iter()
            .map(|r| format!("{}{}", "-".repeat(r.depth), r.label))
            .collect();
        assert_eq!(
            labels,
            [
                "p",
                "-Documentación",
                "--plans",
                "---a",
                "--guia",
                "--README",
                "-Tareas",
                "--Uno",
                "-idea",
            ]
        );
        // "Nueva nota" goes to the real folder of each group.
        let row = |label: &str| rows.iter().find(|r| r.label == label).unwrap();
        let docs = row("Documentación");
        assert_eq!((docs.root, docs.folder.as_str()), (1, "docs"));
        assert_eq!(docs.section, Some(Section::Docs));
        assert_eq!(row("plans").folder, "docs/plans");
        let tasks = row("Tareas");
        assert_eq!((tasks.root, tasks.folder.as_str()), (0, "tareas"));
        assert_eq!(tasks.section, Some(Section::Tasks));
        let collapsed = HashSet::from([docs.key.clone()]);
        assert_eq!(tree.rows(&collapsed, true).len(), 5);
    }

    #[test]
    fn task_files_and_the_folders_that_only_hold_them_are_hidden() {
        let dir = tempfile::tempdir().unwrap();
        for (rel, body) in [
            (
                "Tareas/Uno.md",
                "---\ntype: task\nid: t-000001\nstatus: todo\norder: 1\n---\n",
            ),
            ("Tareas/Tablero.md", "---\ntype: board\n---\n"),
            ("Tareas/adjuntos/t-000001/boceto.txt", "x"),
            ("Tareas/adjuntos/t-000001/foto.png", "x"),
            ("Trabajo/adjuntos/a.png", "x"),
            ("Ideas.md", "x"),
        ] {
            let path = dir.path().join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, body).unwrap();
        }
        let index = Vault::open(vec![Root::new(dir.path(), RootKind::Vault)]).unwrap();
        let tree = Tree::from_vault(&index);
        let labels = |all| {
            tree.rows(&HashSet::new(), all)
                .iter()
                .map(|r| r.label.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            labels(false),
            ["Bóveda", "Trabajo", "adjuntos", "a.png", "Ideas"]
        );
        assert!(labels(true).iter().any(|l| l == "Uno"));
        assert!(labels(true).iter().any(|l| l == "foto.png"));
        // A plain note kept among the tasks keeps its folder.
        std::fs::write(dir.path().join("Tareas/Apuntes.md"), "x").unwrap();
        let index = Vault::open(vec![Root::new(dir.path(), RootKind::Vault)]).unwrap();
        let rows = Tree::from_vault(&index).rows(&HashSet::new(), false);
        assert!(rows.iter().any(|r| r.label == "Tareas"));
        assert!(rows.iter().any(|r| r.label == "Apuntes"));
        assert!(!rows.iter().any(|r| r.label == "Uno"));
    }
}
