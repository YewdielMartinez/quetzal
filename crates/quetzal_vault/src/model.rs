use std::fmt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Where a mounted folder comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RootKind {
    /// Quetzal's own vault.
    Vault,
    /// `<project>/.selachi/notes`. Notes without `project:` belong to `name`.
    SelachiProject {
        name: String,
    },
    SelachiGlobal,
    Dronte,
    /// A folder the user added by hand.
    Manual,
    /// The documentation of a project: the root path is the project folder, but only
    /// `README.md`, `CLAUDE.md`, `AGENTS.md`, `docs/` and the `extra` folders are read.
    /// Build it with [`Root::project_docs`].
    ProjectDocs {
        name: String,
        extra: Vec<String>,
    },
}

/// A mounted folder. It may not exist yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Root {
    pub path: PathBuf,
    pub kind: RootKind,
    pub read_only: bool,
}

impl Root {
    pub fn new(path: impl AsRef<Path>, kind: RootKind) -> Self {
        Self {
            // Drops trailing separators and mixed `/` so ids and watcher paths agree.
            path: path.as_ref().components().collect(),
            kind,
            read_only: false,
        }
    }

    /// The documentation of the project at `path`. `extra` are more folders of the project,
    /// relative to it; the ones that are not (`..`, absolute, hidden, `target`) are dropped.
    pub fn project_docs(
        path: impl AsRef<Path>,
        name: impl Into<String>,
        extra: Vec<String>,
    ) -> Self {
        let extra = extra
            .iter()
            .filter_map(|e| crate::scope::clean_folder(e))
            .collect();
        Self::new(
            path,
            RootKind::ProjectDocs {
                name: name.into(),
                extra,
            },
        )
    }

    /// Whether this is a [`RootKind::ProjectDocs`].
    pub fn is_docs(&self) -> bool {
        matches!(self.kind, RootKind::ProjectDocs { .. })
    }

    pub fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }
}

/// Stable identity of a note: root path plus path relative to it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NoteId(pub(crate) String);

impl NoteId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for NoteId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The front-matter `type`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum NoteKind {
    #[default]
    Note,
    Memory,
    Table,
    Query,
    Chat,
    /// A file `eco_tasks` reads as a task; see [`NoteRecord::task`].
    Task,
    Board,
    Plan,
    /// A file of a project's documentation that is not a plan.
    Document,
}

impl NoteKind {
    pub(crate) fn parse(text: &str) -> Self {
        match text.to_ascii_lowercase().as_str() {
            "memory" => Self::Memory,
            "table" => Self::Table,
            "query" => Self::Query,
            "chat" => Self::Chat,
            "task" => Self::Task,
            "board" => Self::Board,
            "plan" => Self::Plan,
            _ => Self::Note,
        }
    }
}

/// One indexed note.
#[derive(Debug, Clone)]
pub struct NoteRecord {
    pub id: NoteId,
    /// Index into [`Vault::roots`](crate::Vault::roots).
    pub root: usize,
    /// Path relative to the root, with `/`.
    pub rel_path: String,
    pub kind: NoteKind,
    pub project: Option<String>,
    /// `source:` (or the `target:` Dronte writes).
    pub source: Option<String>,
    /// Front-matter tags and `#tags` of the body, without `#`.
    pub tags: Vec<String>,
    /// Targets of the `[[links]]` outside code, as written.
    pub links: Vec<String>,
    /// `dronte://` and `selachi://` URIs found in the body.
    pub references: Vec<String>,
    /// Every front-matter field in file order, known or not.
    pub front_matter: Vec<(String, String)>,
    pub mtime: SystemTime,
    /// Path, title, body and pin, as `eco_notes` sees a note.
    pub doc: eco_notes::Note,
    pub(crate) task: Option<Box<eco_tasks::Task>>,
    pub(crate) problem: Option<String>,
    /// Content hash, only for project documentation.
    pub(crate) hash: Option<String>,
    /// The `links`, `blocked-by` and `plan` entries of the front matter, as written.
    pub(crate) typed: Vec<(crate::LinkKind, String)>,
}

impl NoteRecord {
    pub fn title(&self) -> &str {
        &self.doc.title
    }

    pub fn path(&self) -> &Path {
        &self.doc.path
    }

    /// The fields `eco_tasks` reads, when this is a [`NoteKind::Task`].
    pub fn task(&self) -> Option<&eco_tasks::Task> {
        self.task.as_deref()
    }

    /// The Markdown without front matter.
    pub fn body(&self) -> &str {
        &self.doc.body
    }

    /// The value of a front-matter field (key compared without case).
    pub fn front(&self, key: &str) -> Option<&str> {
        crate::parse::field(&self.front_matter, key)
    }

    /// File name without extension.
    pub fn stem(&self) -> &str {
        let name = self.rel_path.rsplit('/').next().unwrap_or(&self.rel_path);
        name.rsplit_once('.').map_or(name, |(stem, _)| stem)
    }
}

/// A file in a root that is not a note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    pub root: usize,
    pub rel_path: String,
    pub path: PathBuf,
    pub mtime: SystemTime,
    pub len: u64,
}

/// A title that appears as plain text in another note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mention {
    pub id: NoteId,
    /// 0-based line of the body.
    pub line: usize,
    pub text: String,
}

/// What an update did to the index.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChangeSet {
    pub added: Vec<NoteId>,
    pub updated: Vec<NoteId>,
    pub removed: Vec<NoteId>,
    pub attachments_changed: bool,
}

impl ChangeSet {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.updated.is_empty()
            && self.removed.is_empty()
            && !self.attachments_changed
    }
}

/// Result of [`Vault::rename`](crate::Vault::rename).
#[derive(Debug)]
pub struct Renamed {
    /// The note's new id.
    pub id: NoteId,
    /// Notes whose links were rewritten.
    pub updated: Vec<NoteId>,
    /// Notes that link to it but live in a read-only root; their links were left alone.
    pub skipped_read_only: Vec<NoteId>,
    /// Notes whose rewrite failed. The rename itself already happened.
    pub failed: Vec<(NoteId, crate::VaultError)>,
    /// Repo documents that link to it. They are untouched until the user confirms with
    /// [`Vault::rewrite_documents`](crate::Vault::rewrite_documents).
    pub documents: Option<crate::DocumentRewrite>,
    /// Boards that link to it. None is touched until [`BoardRewrite::rewrite`] is called.
    ///
    /// [`BoardRewrite::rewrite`]: crate::BoardRewrite::rewrite
    pub boards: Option<crate::BoardRewrite>,
}
