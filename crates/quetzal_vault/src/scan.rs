//! Which paths belong to the index and how files are read.

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use crate::model::{Attachment, NoteId, NoteKind, NoteRecord, Root, RootKind};
use crate::scope::{self, Ignores};
use crate::{links, parse, reviews};

/// Case-insensitive, separator-independent form of a path (Windows semantics).
pub(crate) fn key(path: &Path) -> String {
    let mut s = path.to_string_lossy().replace('\\', "/").to_lowercase();
    while s.ends_with('/') && !s.ends_with(":/") {
        s.pop();
    }
    s
}

/// Whether `key` is `dir` or lives under it.
pub(crate) fn under(key: &str, dir: &str) -> bool {
    key.strip_prefix(dir)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/') || dir.ends_with('/'))
}

/// The deepest root containing the path. A documentation root only contains its documentation,
/// and wins over another root of the same folder.
pub(crate) fn owner(roots: &[Root], path_key: &str) -> Option<usize> {
    roots
        .iter()
        .enumerate()
        .map(|(i, r)| (i, r, key(&r.path)))
        .filter(|(_, root, root_key)| {
            under(path_key, root_key)
                && match &root.kind {
                    RootKind::ProjectDocs { extra, .. } => {
                        scope::covers(extra, scope::relative(path_key, root_key))
                    }
                    _ => true,
                }
        })
        // `rev` so that the first of two identical roots wins.
        .rev()
        .max_by_key(|(_, root, root_key)| (root_key.len(), root.is_docs()))
        .map(|(i, ..)| i)
}

/// Whether a path relative to its root is left out of the index.
pub(crate) fn skipped(rel: &Path, is_dir: bool) -> bool {
    let names: Vec<String> = rel
        .components()
        .filter_map(|c| match c {
            Component::Normal(n) => Some(n.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect();
    names.iter().enumerate().any(|(i, name)| {
        let last = i + 1 == names.len();
        if last && !is_dir {
            return name.starts_with('.') || name.starts_with("~$") || name.ends_with(".tmp");
        }
        match name.as_str() {
            "target" | "node_modules" => true,
            // Only its `notes` folder is read.
            ".selachi" => names.get(i + 1).map_or(!is_dir, |next| next != "notes"),
            _ => name.starts_with('.'),
        }
    })
}

/// [`skipped`] for a full path inside (or equal to) its owning root.
pub(crate) fn skipped_in(root: &Root, path: &Path, is_dir: bool) -> bool {
    let depth = root.path.components().count();
    let rel: PathBuf = path.components().skip(depth).collect();
    skipped(&rel, is_dir) || (!is_dir && reviews::is_review_file(path))
}

pub(crate) fn is_note(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("md") || e.eq_ignore_ascii_case("txt"))
}

pub(crate) fn rel_string(rel: &Path) -> String {
    rel.to_string_lossy().replace('\\', "/")
}

#[derive(Debug, Clone)]
pub(crate) enum Entry {
    Note {
        record: Box<NoteRecord>,
        len: u64,
        /// Not UTF-8: indexed lossily and never written.
        lossy: bool,
    },
    File(Attachment),
}

impl Entry {
    pub(crate) fn root(&self) -> usize {
        match self {
            Entry::Note { record, .. } => record.root,
            Entry::File(file) => file.root,
        }
    }

    pub(crate) fn stamp(&self) -> (SystemTime, u64) {
        match self {
            Entry::Note { record, len, .. } => (record.mtime, *len),
            Entry::File(file) => (file.mtime, file.len),
        }
    }
}

/// Reads one file of root `index`; `rel` must carry the on-disk casing.
pub(crate) fn load(roots: &[Root], index: usize, rel: &str) -> std::io::Result<Entry> {
    let root = &roots[index];
    let path = root.path.join(rel.split('/').collect::<PathBuf>());
    let meta = fs::metadata(&path)?;
    let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    if !is_note(&path) {
        return Ok(Entry::File(Attachment {
            root: index,
            rel_path: rel.to_string(),
            path,
            mtime,
            len: meta.len(),
        }));
    }
    let bytes = fs::read(&path)?;
    let (raw, lossy) = match String::from_utf8(bytes) {
        Ok(raw) => (raw, false),
        Err(e) => (String::from_utf8_lossy(e.as_bytes()).into_owned(), true),
    };
    let (front_matter, body) = parse::split(&raw);
    let masked = parse::mask_code(body);
    let get = |k: &str| parse::field(&front_matter, k).map(str::to_string);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let project = get("project").or_else(|| match &root.kind {
        RootKind::SelachiProject { name } | RootKind::ProjectDocs { name, .. } => {
            Some(name.clone())
        }
        _ => None,
    });
    let written = get("type").map_or(NoteKind::Note, |t| NoteKind::parse(&t));
    let (kind, task, problem) = if root.is_docs() {
        (document_kind(rel, written), None, None)
    } else {
        classify(rel, &path, &raw, lossy, written)
    };
    let source = get("source").or_else(|| get("target").filter(|t| t.starts_with("dronte://")));
    let record = NoteRecord {
        id: NoteId(format!("{}::{rel}", key(&root.path))),
        root: index,
        rel_path: rel.to_string(),
        kind,
        task,
        problem,
        hash: root.is_docs().then(|| reviews::fingerprint(&raw)),
        typed: links::typed(&front_matter),
        project,
        source,
        // A `#` in repo documentation is rarely a tag of the user's.
        tags: parse::tags(&front_matter, if root.is_docs() { "" } else { &masked }),
        links: eco_notes::links(&masked),
        references: parse::uris(&masked),
        doc: eco_notes::Note {
            title: get("title").unwrap_or(stem),
            pinned: get("pinned").as_deref() == Some("true"),
            body: body.to_string(),
            path,
        },
        front_matter,
        mtime,
    };
    Ok(Entry::Note {
        record: Box::new(record),
        len: meta.len(),
        lossy,
    })
}

/// Files under `docs/**/plans` and `docs/**/specs` are plans.
fn document_kind(rel: &str, written: NoteKind) -> NoteKind {
    let mut folders: Vec<String> = rel.split('/').map(str::to_lowercase).collect();
    folders.pop();
    let planned = folders.first().is_some_and(|f| f == "docs")
        && folders.iter().any(|f| f == "plans" || f == "specs");
    if planned || written == NoteKind::Plan {
        NoteKind::Plan
    } else {
        NoteKind::Document
    }
}

/// The kind of a note, the task `eco_tasks` reads in it and why it cannot be used as written.
fn classify(
    rel: &str,
    path: &Path,
    raw: &str,
    lossy: bool,
    written: NoteKind,
) -> (NoteKind, Option<Box<eco_tasks::Task>>, Option<String>) {
    // A file that is not a task stays an ordinary note.
    let kind = if written == NoteKind::Task {
        NoteKind::Note
    } else {
        written
    };
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("md"))
    {
        return (kind, None, None);
    }
    match eco_tasks::parse_task(path, raw) {
        Ok(Some(_)) if lossy => (kind, None, Some("el archivo no es UTF-8".into())),
        Ok(Some(task)) => (NoteKind::Task, Some(Box::new(task)), None),
        Ok(None) => {
            let unread =
                (written == NoteKind::Task).then(|| "eco_tasks no la lee como tarea".to_string());
            (kind, None, unread)
        }
        Err(reason) => {
            let in_tasks = rel
                .rsplit_once('/')
                .is_some_and(|(dir, _)| dir.eq_ignore_ascii_case("tareas"));
            let ours = matches!(written, NoteKind::Task | NoteKind::Board | NoteKind::Plan);
            (kind, None, (in_tasks || ours).then_some(reason))
        }
    }
}

/// The indexable children of a directory as `(path, is_dir)`. Links are not followed, and folders
/// that are themselves another root are left to it.
pub(crate) fn children(
    roots: &[Root],
    index: usize,
    dir: &Path,
    ignores: &mut Ignores,
) -> Vec<(PathBuf, bool)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let kind = entry.file_type().ok()?;
            if kind.is_symlink() {
                return None;
            }
            let path = entry.path();
            let is_dir = kind.is_dir();
            if skipped_in(&roots[index], &path, is_dir) || !belongs(roots, index, &path, is_dir) {
                return None;
            }
            if roots[index].is_docs() && ignores.ignored(&roots[index].path, &path, is_dir) {
                return None;
            }
            Some((path, is_dir))
        })
        .collect()
}

/// Whether root `index` reads this child: it is its owner, or it is on the way to one of the
/// extra documentation folders.
pub(crate) fn belongs(roots: &[Root], index: usize, path: &Path, is_dir: bool) -> bool {
    let path_key = key(path);
    if owner(roots, &path_key) == Some(index) {
        return true;
    }
    match &roots[index].kind {
        RootKind::ProjectDocs { extra, .. } if is_dir => {
            let root_key = key(&roots[index].path);
            scope::leads_to(extra, scope::relative(&path_key, &root_key))
        }
        _ => false,
    }
}
