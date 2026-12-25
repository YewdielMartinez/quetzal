//! Links, review state and comments of plans and documents, one JSON file per note in
//! `.selachi/notes/revisiones/` of its project (or of its root, outside a project). The notes
//! themselves are never written here.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use eco_tasks::{PlanStatus, Problem};
use serde_json::{json, Value};

use crate::error::VaultError;
use crate::model::{NoteId, NoteRecord, Root, RootKind};
use crate::scan::key;
use crate::vault::Vault;

const FOLDER: [&str; 3] = [".selachi", "notes", "revisiones"];
const VERSION: u64 = 1;

/// A comment on a plan or a document, tied to one of its headings or to the whole text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comment {
    pub id: u64,
    /// The `eco_tasks::split_plan` key of the heading; `None` for the whole document. A key
    /// that no heading has any more leaves the comment "Sin ubicar".
    pub heading: Option<String>,
    /// The heading as it read when the comment was written.
    pub title: String,
    pub text: String,
    pub at: String,
}

/// Where the review files of a root live and what goes before a path of that root.
fn home(root: &Root) -> (PathBuf, &'static str) {
    if matches!(root.kind, RootKind::SelachiProject { .. }) {
        let inside = key(&root.path).ends_with("/.selachi/notes");
        if let Some(project) = root.path.parent().and_then(Path::parent).filter(|_| inside) {
            return (project.to_path_buf(), ".selachi/notes/");
        }
    }
    (root.path.clone(), "")
}

/// Whether a document changed since the user reviewed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewState {
    NotReviewed,
    Reviewed {
        status: Option<PlanStatus>,
        at: String,
    },
    /// "Cambió desde tu revisión".
    Changed {
        status: Option<PlanStatus>,
        at: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
struct ReviewFile {
    path: PathBuf,
    value: Value,
}

#[derive(Debug, Default)]
pub(crate) struct Reviews {
    /// By the file key of the document.
    by_doc: BTreeMap<String, ReviewFile>,
    pub broken: Vec<Problem>,
}

/// FNV-1a, stable between builds and machines.
fn fnv(bytes: impl IntoIterator<Item = u8>) -> u64 {
    bytes.into_iter().fold(0xcbf2_9ce4_8422_2325, |hash, b| {
        (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The content of a file without its BOM and line ending style, which git may change.
pub(crate) fn fingerprint(raw: &str) -> String {
    let text = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    format!("fnv1a:{:016x}", fnv(text.bytes().filter(|&b| b != b'\r')))
}

pub(crate) fn is_review_file(path: &Path) -> bool {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
    {
        return false;
    }
    let mut parents = path.ancestors().skip(1);
    FOLDER.iter().rev().all(|name| {
        parents
            .next()
            .and_then(Path::file_name)
            .is_some_and(|n| n.eq_ignore_ascii_case(name))
    })
}

/// Whether a change at `path` can change review data.
pub(crate) fn concerns(path: &Path) -> bool {
    let path = key(path);
    path.contains("/.selachi/notes/revisiones")
        || path.ends_with("/.selachi")
        || path.ends_with("/.selachi/notes")
}

fn folder(project: &Path) -> PathBuf {
    FOLDER.iter().fold(project.to_path_buf(), |p, n| p.join(n))
}

fn parse(text: &str) -> Option<Value> {
    let value: Value = serde_json::from_str(text).ok()?;
    let ok = value.get("version").and_then(Value::as_u64) == Some(VERSION)
        && value.get("document").and_then(Value::as_str).is_some();
    ok.then_some(value)
}

/// The document a review file is about, inside `project`.
fn document_path(project: &Path, value: &Value) -> Option<PathBuf> {
    let rel = Path::new(value.get("document")?.as_str()?);
    let inside = rel.components().all(|c| matches!(c, Component::Normal(_)));
    inside.then(|| project.join(rel))
}

fn file_name(rel: &str) -> String {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    let stem: String = name
        .rsplit_once('.')
        .map_or(name, |(stem, _)| stem)
        .chars()
        .take(40)
        .collect();
    format!("{stem}-{:016x}.json", fnv(rel.to_lowercase().bytes()))
}

fn render(value: &Value) -> String {
    let mut text = serde_json::to_string_pretty(value).unwrap_or_default();
    text.push('\n');
    text
}

fn strings(value: &Value) -> Vec<String> {
    value
        .get("links")
        .and_then(Value::as_array)
        .map(|links| {
            links
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

impl Reviews {
    pub fn load(roots: &[Root]) -> Self {
        let mut out = Self::default();
        let mut seen = BTreeSet::new();
        for base in roots.iter().map(|r| home(r).0) {
            if !seen.insert(key(&base)) {
                continue;
            }
            let Ok(entries) = fs::read_dir(folder(&base)) else {
                continue;
            };
            let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            files.sort();
            for path in files.into_iter().filter(|p| is_review_file(p)) {
                let value = fs::read_to_string(&path).ok().and_then(|t| parse(&t));
                let doc = value.as_ref().and_then(|v| document_path(&base, v));
                let reason = match (value, doc) {
                    (Some(value), Some(doc)) => match out.by_doc.entry(key(&doc)) {
                        std::collections::btree_map::Entry::Vacant(slot) => {
                            slot.insert(ReviewFile { path, value });
                            continue;
                        }
                        _ => "hay otra revisión del mismo documento",
                    },
                    _ => "revisión ilegible",
                };
                out.broken.push(Problem {
                    path,
                    reason: reason.into(),
                });
            }
        }
        out
    }

    /// File keys of the documents whose data is not the same in `other`.
    pub fn differences(&self, other: &Self) -> Vec<String> {
        let changed = |a: &Self, b: &Self| {
            a.by_doc
                .iter()
                .filter(|(k, v)| b.by_doc.get(*k) != Some(*v))
                .map(|(k, _)| k.clone())
                .collect::<Vec<_>>()
        };
        let mut out = changed(self, other);
        out.extend(changed(other, self));
        out.sort();
        out.dedup();
        out
    }
}

impl Vault {
    /// The folder a note's review file hangs from, the path it is recorded under and the note.
    fn review_home(&self, id: &NoteId) -> Result<(PathBuf, String, &NoteRecord), VaultError> {
        let note = self
            .get(id)
            .ok_or_else(|| VaultError::NotFound(id.clone()))?;
        let root = self
            .roots
            .get(note.root)
            .ok_or_else(|| VaultError::NotFound(id.clone()))?;
        let (base, prefix) = home(root);
        Ok((base, format!("{prefix}{}", note.rel_path), note))
    }

    /// The content a review covers: the whole file of repo documentation, else the body, so
    /// that a change of state or of fields is not a change of the text.
    fn reviewed_hash(&self, note: &NoteRecord) -> String {
        note.hash
            .clone()
            .unwrap_or_else(|| fingerprint(note.body()))
    }

    fn review_value(&self, note: &NoteRecord) -> Option<&Value> {
        self.reviews.by_doc.get(&key(note.path())).map(|f| &f.value)
    }

    pub(crate) fn stored_links(&self, note: &NoteRecord) -> Vec<String> {
        self.review_value(note).map(strings).unwrap_or_default()
    }

    /// Reads the review file of a note from disk, lets `change` edit it and writes it back.
    /// A file that cannot be read is never rewritten.
    fn edit_review(&mut self, id: &NoteId, change: impl Fn(&mut Value)) -> Result<(), VaultError> {
        let (base, rel, note) = self.review_home(id)?;
        let doc_key = key(note.path());
        let root = &self.roots[note.root];
        if root.read_only {
            return Err(VaultError::ReadOnly(note.path().to_path_buf()));
        }
        let project = match &root.kind {
            RootKind::ProjectDocs { name, .. } | RootKind::SelachiProject { name } => {
                Some(name.clone())
            }
            _ => None,
        };
        let path = self
            .reviews
            .by_doc
            .get(&doc_key)
            .map_or_else(|| folder(&base).join(file_name(&rel)), |f| f.path.clone());
        // Nothing of ours is written through a link that a repository could plant.
        let mut at = base.clone();
        for part in FOLDER {
            at.push(part);
            if fs::symlink_metadata(&at).is_ok_and(|m| m.file_type().is_symlink()) {
                return Err(VaultError::BrokenReview(at));
            }
        }
        fs::create_dir_all(&at)?;
        for _ in 0..3 {
            let old = match fs::read_to_string(&path) {
                Ok(text) => Some(text),
                Err(e) if e.kind() == ErrorKind::NotFound => None,
                Err(e) => return Err(e.into()),
            };
            let mut value = match &old {
                Some(text) => parse(text).ok_or_else(|| VaultError::BrokenReview(path.clone()))?,
                None => json!({ "version": VERSION, "document": rel, "links": [] }),
            };
            // Two documents whose names hash alike must not share a file.
            if document_path(&base, &value).map(|p| key(&p)) != Some(doc_key.clone()) {
                return Err(VaultError::BrokenReview(path));
            }
            change(&mut value);
            let text = render(&value);
            let written = match &old {
                Some(old) => eco_tasks::replace_if_unchanged(&path, old, &text)?,
                None => match eco_tasks::create_new_file(&path, &text) {
                    Ok(()) => true,
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => false,
                    Err(e) => return Err(e.into()),
                },
            };
            if written {
                self.reviews
                    .by_doc
                    .insert(doc_key, ReviewFile { path, value });
                // Linking gives the project its identity; a broken `project.json` is left as
                // it is and does not stop the link.
                if let Some(name) = &project {
                    let _ = eco_project::ensure(&base, name);
                }
                return Ok(());
            }
        }
        Err(VaultError::Changed(path))
    }

    /// Links a note to a `[[name]]` or a URI, keeping the link beside it: its file is not
    /// touched.
    pub fn add_review_link(&mut self, id: &NoteId, target: &str) -> Result<(), VaultError> {
        let target = target.trim().to_string();
        if target.is_empty() || target.contains(['\n', '\r']) {
            return Err(VaultError::InvalidName);
        }
        self.edit_review(id, |value| {
            let mut links = strings(value);
            if !links.contains(&target) {
                links.push(target.clone());
            }
            value["links"] = json!(links);
        })
    }

    /// Removes a link added with [`Vault::add_review_link`].
    pub fn remove_review_link(&mut self, id: &NoteId, target: &str) -> Result<(), VaultError> {
        self.edit_review(id, |value| {
            let mut links = strings(value);
            links.retain(|l| l != target.trim());
            value["links"] = json!(links);
        })
    }

    /// The links kept beside a note, the ones that can be removed.
    pub fn review_links(&self, id: &NoteId) -> Vec<String> {
        self.get(id)
            .map(|n| self.stored_links(n))
            .unwrap_or_default()
    }

    fn require_document(&self, id: &NoteId) -> Result<(), VaultError> {
        let note = self
            .get(id)
            .ok_or_else(|| VaultError::NotFound(id.clone()))?;
        if self.roots.get(note.root).is_some_and(Root::is_docs) {
            Ok(())
        } else {
            Err(VaultError::NotADocument(id.clone()))
        }
    }

    /// [`Vault::add_review_link`] for a repo document only.
    pub fn add_document_link(&mut self, id: &NoteId, target: &str) -> Result<(), VaultError> {
        self.require_document(id)?;
        self.add_review_link(id, target)
    }

    /// Removes a link added with [`Vault::add_document_link`].
    pub fn remove_document_link(&mut self, id: &NoteId, target: &str) -> Result<(), VaultError> {
        self.require_document(id)?;
        self.remove_review_link(id, target)
    }

    /// Records that the user reviewed the note as it is indexed now. `now` is the caller's
    /// clock. Only the user approves: agents must not be given this.
    pub fn set_review(
        &mut self,
        id: &NoteId,
        status: Option<PlanStatus>,
        now: &str,
    ) -> Result<(), VaultError> {
        let note = self
            .get(id)
            .ok_or_else(|| VaultError::NotFound(id.clone()))?;
        let review = json!({
            "status": status.map(PlanStatus::as_str),
            "hash": self.reviewed_hash(note),
            "at": now,
        });
        self.edit_review(id, |value| value["review"] = review.clone())
    }

    pub fn review_state(&self, id: &NoteId) -> Result<ReviewState, VaultError> {
        let note = self
            .get(id)
            .ok_or_else(|| VaultError::NotFound(id.clone()))?;
        let Some(review) = self.review_value(note).and_then(|v| v.get("review")) else {
            return Ok(ReviewState::NotReviewed);
        };
        let text = |name: &str| review.get(name).and_then(Value::as_str);
        let status = text("status").and_then(PlanStatus::parse);
        let at = text("at").unwrap_or_default().to_string();
        Ok(if text("hash") == Some(&self.reviewed_hash(note)) {
            ReviewState::Reviewed { status, at }
        } else {
            ReviewState::Changed { status, at }
        })
    }

    /// The comments on a note, oldest first.
    pub fn comments(&self, id: &NoteId) -> Vec<Comment> {
        let list = self
            .get(id)
            .and_then(|n| self.review_value(n))
            .and_then(|v| v.get("comments"))
            .and_then(Value::as_array);
        list.into_iter()
            .flatten()
            .filter_map(|c| {
                let text = |name: &str| c.get(name).and_then(Value::as_str).map(str::to_string);
                Some(Comment {
                    id: c.get("id").and_then(Value::as_u64)?,
                    heading: text("heading"),
                    title: text("title").unwrap_or_default(),
                    text: text("text")?,
                    at: text("at").unwrap_or_default(),
                })
            })
            .collect()
    }

    /// Adds a comment. `heading` is `(key, text)` of the heading it is about.
    pub fn add_comment(
        &mut self,
        id: &NoteId,
        heading: Option<(&str, &str)>,
        text: &str,
        now: &str,
    ) -> Result<(), VaultError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(VaultError::InvalidName);
        }
        self.edit_review(id, |value| {
            let mut list = value
                .get("comments")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let next = list
                .iter()
                .filter_map(|c| c.get("id").and_then(Value::as_u64))
                .max()
                .unwrap_or(0)
                + 1;
            list.push(json!({
                "id": next,
                "heading": heading.map(|h| h.0),
                "title": heading.map(|h| h.1),
                "text": text,
                "at": now,
            }));
            value["comments"] = json!(list);
        })
    }

    pub fn remove_comment(&mut self, id: &NoteId, comment: u64) -> Result<(), VaultError> {
        self.edit_review(id, |value| {
            if let Some(list) = value.get_mut("comments").and_then(Value::as_array_mut) {
                list.retain(|c| c.get("id").and_then(Value::as_u64) != Some(comment));
            }
        })
    }

    /// Takes the review data of a renamed document to its new name.
    pub(crate) fn move_review(&mut self, old_doc: &str, new_id: &NoteId) -> Result<(), VaultError> {
        let Some(old) = self.reviews.by_doc.get(old_doc).cloned() else {
            return Ok(());
        };
        let Ok((project, rel, note)) = self.review_home(new_id) else {
            return Ok(());
        };
        let doc_key = key(note.path());
        let path = folder(&project).join(file_name(&rel));
        let mut value = old.value.clone();
        value["document"] = json!(rel);
        let text = render(&value);
        if key(&path) == key(&old.path) {
            crate::write::write_atomic(&path, &text)?;
        } else {
            eco_tasks::create_new_file(&path, &text)?;
            fs::remove_file(&old.path)?;
        }
        self.reviews.by_doc.remove(old_doc);
        self.reviews
            .by_doc
            .insert(doc_key, ReviewFile { path, value });
        Ok(())
    }

    /// Replaces stored link texts of every document, after a rename. These files are Quetzal's.
    pub(crate) fn rewrite_stored_links(
        &mut self,
        docs: &[NoteId],
        rewrite: impl Fn(&str) -> String,
    ) -> Vec<(NoteId, VaultError)> {
        let mut failed = Vec::new();
        for id in docs {
            let stored = self
                .get(id)
                .map(|n| self.stored_links(n))
                .unwrap_or_default();
            if stored.iter().all(|l| rewrite(l) == *l) {
                continue;
            }
            let result = self.edit_review(id, |value| {
                let links: Vec<String> = strings(value).iter().map(|l| rewrite(l)).collect();
                value["links"] = json!(links);
            });
            if let Err(e) = result {
                failed.push((id.clone(), e));
            }
        }
        failed
    }
}
