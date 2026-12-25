//! Whiteboards (`.excalidraw` files): what the index keeps of them.
//!
//! Every `.excalidraw` file of a root (`Pizarras/` in the vault, `.selachi/notes/pizarras/` in a
//! project, or anywhere else) is indexed: its title is the file name, its text is what its
//! elements say, and its links are each element's `link` plus the `[[links]]` and app URIs inside
//! texts. Deleted elements and `files` (the base64 images) are not read. They also stay listed in
//! [`Vault::attachments`], and a link that leads to one is a [`LinkTarget::File`](crate::LinkTarget).
//!
//! # Card format
//!
//! A card is a normal Excalidraw element, so it reads well anywhere:
//!
//! * a `rectangle` with a bound `text` element (`containerId`) holding the target's title;
//! * `link`: the target, the only place it is written. `quetzal://note/<path>` (notes, plans,
//!   documents; [`Vault::card_link`]), `quetzal://task/<id>`, `quetzal://canvas/<path>`
//!   ([`Vault::board_link`]), `dronte://…`, `selachi://…` or `[[name]]`;
//! * `customData.quetzal`: `{"card": 1, "kind": "<note|task|plan|document|board|table|chat>"}`.
//!
//! The live title and status come from [`Vault::card`] on `link`; the bound text is what is shown
//! outside Quetzal and is updated by [`BoardRewrite`](crate::BoardRewrite) after a rename.
//!
//! A board that is not readable JSON, or is over the size limit, is indexed by name only
//! ([`BoardRecord::damaged`]).

use std::collections::HashSet;
use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::Value;

use crate::model::{Attachment, RootKind};
use crate::scan::key;
use crate::vault::Vault;
use crate::{board_json, parse};

pub(crate) const EXTENSION: &str = "excalidraw";
/// Longest indexed text of one board, in bytes.
const MAX_TEXT: usize = 64 * 1024;
const MAX_LINKS: usize = 1000;
/// Schemes of the links that can lead somewhere the index knows.
const SCHEMES: [&str; 3] = ["quetzal://", "dronte://", "selachi://"];

/// Stable identity of a board: root path plus path relative to it, like [`NoteId`](crate::NoteId).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BoardId(pub(crate) String);

impl BoardId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One indexed board.
#[derive(Debug, Clone)]
pub struct BoardRecord {
    pub id: BoardId,
    /// Index into [`Vault::roots`].
    pub root: usize,
    /// Path relative to the root, with `/`.
    pub rel_path: String,
    pub project: Option<String>,
    /// `[[name]]` or a URI, each once.
    pub links: Vec<String>,
    pub mtime: SystemTime,
    pub(crate) len: u64,
    /// Could not be read as a board: only its name is known.
    pub damaged: bool,
    /// Path, title and element text, as `eco_notes` searches them.
    pub(crate) doc: eco_notes::Note,
}

impl BoardRecord {
    pub fn title(&self) -> &str {
        &self.doc.title
    }

    pub fn path(&self) -> &Path {
        &self.doc.path
    }

    /// The text of its elements, one per line, capped.
    pub fn text(&self) -> &str {
        &self.doc.body
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Content {
    text: String,
    links: Vec<String>,
    damaged: bool,
}

/// A board read away from the index, with what the file was then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Preread {
    mtime: SystemTime,
    len: u64,
    content: Content,
}

pub(crate) fn is_board(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(EXTENSION))
}

/// Reads a board before the index is locked. `None` when the file cannot be opened now.
pub(crate) fn preread(path: &Path) -> Option<Preread> {
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    Some(Preread {
        mtime: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
        len: meta.len(),
        content: read(path)?,
    })
}

/// Every board file below `dir`; links are not followed.
pub(crate) fn below(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => below(&entry.path(), found),
            Ok(kind) if kind.is_file() && is_board(&entry.path()) => found.push(entry.path()),
            _ => {}
        }
    }
}

fn read(path: &Path) -> Option<Content> {
    let limit = eco_canvas::store::MAX_BYTES;
    let mut bytes = Vec::new();
    let file = File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    if size <= limit {
        bytes.reserve_exact(size as usize);
        file.take(limit + 1).read_to_end(&mut bytes).ok()?;
    }
    let content = String::from_utf8(bytes)
        .ok()
        .filter(|_| size <= limit)
        .and_then(|text| extract(&text));
    Some(content.unwrap_or(Content {
        damaged: true,
        ..Content::default()
    }))
}

fn extract(text: &str) -> Option<Content> {
    let mut out = Content::default();
    let mut seen = HashSet::new();
    let mut link = |out: &mut Content, link: String| {
        if out.links.len() < MAX_LINKS && seen.insert(link.clone()) {
            out.links.push(link);
        }
    };
    board_json::elements(text, |element| {
        if element.get("isDeleted").and_then(Value::as_bool) == Some(true) {
            return;
        }
        let field = |name: &str| element.get(name).and_then(Value::as_str);
        if let Some(to) = field("link").map(str::trim) {
            if to.starts_with("[[") || SCHEMES.iter().any(|s| to.starts_with(s)) {
                link(&mut out, to.to_string());
            }
        }
        if field("type") != Some("text") {
            return;
        }
        let Some(said) = field("originalText").or_else(|| field("text")) else {
            return;
        };
        for name in eco_notes::links(said) {
            link(&mut out, format!("[[{name}]]"));
        }
        for uri in parse::uris(said) {
            link(&mut out, uri);
        }
        let mut end = said.len().min(MAX_TEXT.saturating_sub(out.text.len()));
        while !said.is_char_boundary(end) {
            end -= 1;
        }
        if end > 0 {
            out.text.push_str(&said[..end]);
            out.text.push('\n');
        }
    })?;
    Some(out)
}

impl Vault {
    /// Keeps the record of a board file up to date; unchanged files are not read again.
    pub(crate) fn load_board(&mut self, file_key: &str, file: &Attachment) {
        let known = self.boards.get(file_key).is_some_and(|b| {
            (b.mtime, b.len, b.root) == (file.mtime, file.len, file.root)
                && b.rel_path == file.rel_path
        });
        if known {
            return;
        }
        // A file that cannot be opened now, or that changed after the watcher read it, keeps
        // what was known: another event follows.
        let content = match self.preread.remove(file_key) {
            Some(ready) if (ready.mtime, ready.len) == (file.mtime, file.len) => ready.content,
            Some(_) => return,
            None => match read(&file.path) {
                Some(content) => content,
                None => return,
            },
        };
        let root = &self.roots[file.root];
        let project = match &root.kind {
            RootKind::SelachiProject { name } | RootKind::ProjectDocs { name, .. } => {
                Some(name.clone())
            }
            _ => None,
        };
        let title = file
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned());
        let record = BoardRecord {
            id: BoardId(format!("{}::{}", key(&root.path), file.rel_path)),
            root: file.root,
            rel_path: file.rel_path.clone(),
            project,
            links: content.links,
            mtime: file.mtime,
            len: file.len,
            damaged: content.damaged,
            doc: eco_notes::Note {
                title: title.unwrap_or_default(),
                pinned: false,
                body: content.text,
                path: PathBuf::from(&file.path),
            },
        };
        self.boards.insert(file_key.to_string(), record);
    }
}
