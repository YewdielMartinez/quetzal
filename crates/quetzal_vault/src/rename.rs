//! Renaming, and keeping what linked to the old name linked.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::Path;

use crate::board_rewrite::BoardRewrite;
use crate::error::VaultError;
use crate::links::LinkTarget;
use crate::model::{NoteId, Renamed};
use crate::parse;
use crate::query::{link_target, strip_note_ext};
use crate::scan::{self, key};
use crate::scope;
use crate::vault::{Log, Vault};
use crate::write::write_atomic;

/// The front matter keys whose entries are links.
const LINK_KEYS: [&str; 3] = ["links", "blocked-by", "plan"];

/// Links of repo documents that still name a renamed note, waiting for the user's word.
#[derive(Debug, Clone)]
pub struct DocumentRewrite {
    /// The documents that would change.
    pub documents: Vec<NoteId>,
    names: Names,
}

/// What a rename turns into what.
#[derive(Debug, Clone)]
pub(crate) struct Names {
    /// Lowercase names that reached the note.
    pub(crate) old: HashSet<String>,
    pub(crate) renamed: NoteId,
    pub(crate) stem: String,
}

impl Names {
    /// The new spelling of `old` (a link target without alias), or `None` when it is another's.
    fn new_name(&self, old: &str, qualified: Option<&str>) -> Option<String> {
        if !self.old.contains(&link_target(old).to_lowercase()) {
            return None;
        }
        let mut new = match qualified {
            Some(path) => path.to_string(),
            None => match old.rsplit_once('/') {
                Some((dir, _)) => format!("{dir}/{}", self.stem),
                None => self.stem.clone(),
            },
        };
        new.push_str(&old[strip_note_ext(old).len()..]);
        Some(new)
    }

    /// `text` with the `[[links]]` inside `range` rewritten; `masked` blanks its code.
    pub(crate) fn wiki(&self, text: &str, masked: &str, qualified: Option<&str>) -> String {
        let mut out = text.to_string();
        for span in parse::wiki_spans(masked).into_iter().rev() {
            let inner = &text[span.clone()];
            let end = inner.find(['|', '#']).unwrap_or(inner.len());
            // `\|` is how Obsidian writes the alias separator inside tables.
            let old = inner[..end].trim_end_matches('\\').trim();
            if let Some(new) = self.new_name(old, qualified) {
                let start = span.start + (old.as_ptr() as usize - inner.as_ptr() as usize);
                out.replace_range(start..start + old.len(), &new);
            }
        }
        out
    }

    /// One front matter value: its `[[links]]` and, for `blocked-by`, `plan` and `links`, the
    /// entries written as bare names.
    fn value(&self, value: &str, qualified: Option<&str>) -> String {
        let mut out = self.wiki(value, value, qualified);
        let mut from = 0;
        for item in eco_tasks::parse_list(&out) {
            if item.contains("[[") || item.contains("://") {
                continue;
            }
            let Some(at) = out[from..].find(&item).map(|at| from + at) else {
                continue;
            };
            from = at + item.len();
            let Some(mut new) = self.new_name(&item, qualified) else {
                continue;
            };
            let quoted = out[..at].ends_with(['"', '\'']);
            if !quoted && new.contains(',') {
                new = format!("\"{new}\"");
            }
            out.replace_range(at..at + item.len(), &new);
            from = at + new.len();
        }
        out
    }

    /// The whole file: link entries of the front matter and links of the body outside code.
    fn file(&self, raw: &str, qualified: Option<&str>) -> String {
        let (_, body) = parse::split(raw);
        let mut out = String::with_capacity(raw.len());
        let mut linking = false;
        for line in raw[..raw.len() - body.len()].split_inclusive('\n') {
            let text = line.trim_end_matches(['\r', '\n']);
            let start = if text.starts_with([' ', '\t']) || text.starts_with('-') {
                // An item of the list above; the `---` lines are not.
                text.find("- ").map(|at| at + 2)
            } else {
                let key = text.split_once(':').map(|(k, _)| k);
                linking = key.is_some_and(|k| LINK_KEYS.contains(&k.to_lowercase().as_str()));
                key.map(|k| k.len() + 1)
            };
            match start.filter(|_| linking) {
                Some(at) => {
                    out.push_str(&text[..at]);
                    out.push_str(&self.value(&text[at..], qualified));
                    out.push_str(&line[text.len()..]);
                }
                None => out.push_str(line),
            }
        }
        out.push_str(&self.wiki(body, &parse::mask_code(body), qualified));
        out
    }
}

impl Vault {
    /// Renames the note (same folder and extension) and rewrites what pointed to it: `[[links]]`,
    /// `blocked-by`, `plan` and `links`. The file name is `new_title` made safe; an existing
    /// `title:` field gets `new_title`. Repo documents that link to it are not touched: see
    /// [`Renamed::documents`].
    pub fn rename(&mut self, id: &NoteId, new_title: &str) -> Result<Renamed, VaultError> {
        let note = self.editable(id)?;
        let new_title = new_title.trim();
        let stem = eco_notes::sanitize_name(new_title)
            .filter(|s| !s.contains(['[', ']', '#', '^', '|']))
            .filter(|_| !new_title.contains(['[', ']', '#', '^', '|', '\n', '\r']))
            .ok_or(VaultError::InvalidName)?;
        let (root, old_rel, old_path) =
            (note.root, note.rel_path.clone(), note.path().to_path_buf());
        let had_title = note.front("title").is_some();
        let task_id = note.task.as_ref().map(|t| t.id.as_str().to_string());
        let ext = old_path
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_else(|| "md".to_string());
        let file = format!("{stem}.{ext}");
        let new_path = old_path.with_file_name(&file);
        let new_rel = match old_rel.rsplit_once('/') {
            Some((dir, _)) => format!("{dir}/{file}"),
            None => file,
        };
        if key(&new_path) != key(&old_path) && new_path.exists() {
            return Err(VaultError::Exists(new_path));
        }
        // A document renamed out of the documentation would vanish.
        if self.roots[root].is_docs() && scan::owner(&self.roots, &key(&new_path)) != Some(root) {
            return Err(VaultError::InvalidName);
        }

        // Which link texts point here, decided before anything moves. A task id survives the
        // rename, so it stays as written.
        let mut old = HashSet::new();
        let mut sources = Vec::new();
        for note in self.notes() {
            let mut linked = false;
            for (kind, text) in self.raw_links(note) {
                if !text.contains("://")
                    && self.resolve(note, kind, &text) == LinkTarget::Note(id.clone())
                {
                    let name = Self::asked(&text);
                    if Some(&name) != task_id.as_ref() {
                        old.insert(name);
                        linked = true;
                    }
                }
            }
            if linked {
                sources.push(note.id.clone());
            }
        }

        let boards = self.boards_before_rename(id);

        // Agents must not claim a task while its blockers name nothing.
        let _lock = match old_path.parent().filter(|_| task_id.is_some()) {
            Some(dir) => Some(eco_tasks::lock_file(dir, eco_tasks::LOCK_FILE)?),
            None => None,
        };
        fs::rename(&old_path, &new_path)?;
        let title_error = if had_title && !scope::is_protected(&self.roots, &new_path) {
            set_title(&new_path, new_title).err()
        } else {
            None
        };
        self.remove_file(&key(&old_path), &mut Log::default());
        self.reload(root, &new_rel);
        let new_id = self.resolve_id(&new_path)?;

        let mut out = Renamed {
            id: new_id.clone(),
            updated: Vec::new(),
            skipped_read_only: Vec::new(),
            failed: Vec::new(),
            documents: None,
            boards: None::<BoardRewrite>,
        };
        out.boards = self.boards_after_rename(boards, &new_id, &stem);
        if let Some(e) = title_error {
            out.failed.push((new_id.clone(), e.into()));
        }
        if let Err(e) = self.move_review(&key(&old_path), &new_id) {
            out.failed.push((new_id.clone(), e));
        }
        for source in &mut sources {
            if source == id {
                *source = new_id.clone();
            }
        }
        let names = Names {
            old,
            renamed: new_id,
            stem,
        };
        let stored = self.rewrite_stored_links(&sources, |link| names.value(link, None));
        out.failed.extend(stored);
        let mut documents = Vec::new();
        for source in sources {
            let repo = self
                .get(&source)
                .is_some_and(|n| scope::is_protected(&self.roots, n.path()));
            match self.rewrite_note(&source, &names, !repo) {
                Ok(false) => {}
                Ok(true) if repo => documents.push(source),
                Ok(true) => out.updated.push(source),
                Err(VaultError::ReadOnly(_)) => out.skipped_read_only.push(source),
                Err(e) => out.failed.push((source, e)),
            }
        }
        out.documents = (!documents.is_empty()).then_some(DocumentRewrite { documents, names });
        Ok(out)
    }

    /// Rewrites the links of repo documents that a rename left behind, once the user confirms.
    /// Returns what changed and what failed.
    pub fn rewrite_documents(&mut self, pending: &DocumentRewrite) -> RewriteOutcome {
        let mut out = RewriteOutcome::default();
        for document in &pending.documents {
            match self.rewrite_note(document, &pending.names, true) {
                Ok(true) => out.updated.push(document.clone()),
                Ok(false) => {}
                Err(e) => out.failed.push((document.clone(), e)),
            }
        }
        out
    }

    /// Whether the note's file has to change; `write` also changes it.
    fn rewrite_note(
        &mut self,
        source: &NoteId,
        names: &Names,
        write: bool,
    ) -> Result<bool, VaultError> {
        let note = self.editable(source)?;
        let (root, rel, path) = (note.root, note.rel_path.clone(), note.path().to_path_buf());
        // When the bare name would now reach another note, spell the path.
        let renamed = self
            .get(&names.renamed)
            .ok_or_else(|| VaultError::NotFound(names.renamed.clone()))?;
        let ambiguous = self
            .resolve_from_root(&names.stem, Some(root))
            .is_none_or(|n| n.id != names.renamed);
        let qualified = ambiguous.then(|| strip_note_ext(&renamed.rel_path).to_string());
        for _ in 0..3 {
            let raw = fs::read_to_string(&path)?;
            let text = names.file(&raw, qualified.as_deref());
            if text == raw {
                return Ok(false);
            }
            if !write {
                return Ok(true);
            }
            if eco_tasks::replace_if_unchanged(&path, &raw, &text)? {
                self.reload(root, &rel);
                return Ok(true);
            }
        }
        Err(VaultError::Changed(path))
    }
}

/// What [`Vault::rewrite_documents`] did.
#[derive(Debug, Default)]
pub struct RewriteOutcome {
    pub updated: Vec<NoteId>,
    pub failed: Vec<(NoteId, VaultError)>,
}

/// Rewrites the `title:` line of the front matter.
fn set_title(path: &Path, title: &str) -> io::Result<()> {
    let raw = fs::read_to_string(path)?;
    let (_, body) = parse::split(&raw);
    let front = &raw[..raw.len() - body.len()];
    let mut out = String::with_capacity(raw.len() + title.len());
    for line in front.split_inclusive('\n') {
        let is_title = line
            .split_once(':')
            .is_some_and(|(k, _)| k.eq_ignore_ascii_case("title"));
        if is_title {
            let ending = &line[line.trim_end_matches(['\r', '\n']).len()..];
            out.push_str(&format!("title: {title}{ending}"));
        } else {
            out.push_str(line);
        }
    }
    out.push_str(body);
    write_atomic(path, &out)
}
