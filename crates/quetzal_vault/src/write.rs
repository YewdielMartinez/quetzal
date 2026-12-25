//! Writes. Every file goes through a hidden temporary file and a rename.

use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write as _};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::VaultError;
use crate::model::{NoteId, NoteRecord, Root};
use crate::parse;
use crate::scan::{self, key};
use crate::scope;
use crate::vault::{Log, Vault};

pub(crate) fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let tmp = path.with_file_name(format!(
        ".quetzal-{}-{}.tmp",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let written = (|| {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    written
}

/// A file name Windows accepts as written.
fn valid_component(name: &str) -> bool {
    !name.ends_with(['.', ' '])
        && !name
            .chars()
            .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
        && eco_notes::sanitize_name(name.split('.').next().unwrap_or(name)).is_some()
}

impl Vault {
    fn writable(&self, root: usize) -> Result<&Root, VaultError> {
        let root = self.roots.get(root).ok_or(VaultError::InvalidName)?;
        if root.read_only {
            return Err(VaultError::ReadOnly(root.path.clone()));
        }
        Ok(root)
    }

    pub(crate) fn editable(&self, id: &NoteId) -> Result<&NoteRecord, VaultError> {
        let note = self
            .get(id)
            .ok_or_else(|| VaultError::NotFound(id.clone()))?;
        self.writable(note.root)?;
        if self.is_lossy(id) {
            return Err(VaultError::NotUtf8(note.path().to_path_buf()));
        }
        Ok(note)
    }

    pub(crate) fn reload(&mut self, root: usize, rel: &str) {
        self.load_file(root, rel, &mut Log::default());
    }

    /// Creates `rel_path` (`.md` added when it has no note extension) in root number `root`.
    /// `title` is stored as front matter only when it differs from the file name.
    pub fn create_note(
        &mut self,
        root: usize,
        rel_path: &str,
        title: &str,
        front_matter: &[(&str, &str)],
        body: &str,
    ) -> Result<NoteId, VaultError> {
        let base = self.writable(root)?.path.clone();
        let mut rel = rel_path.replace('\\', "/");
        if !scan::is_note(Path::new(&rel)) {
            rel.push_str(".md");
        }
        let relative = Path::new(&rel);
        let safe = rel.split('/').all(valid_component)
            && relative
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
            && !scan::skipped(relative, false);
        let path = base.join(rel.split('/').collect::<PathBuf>());
        // Inside a nested root the note belongs to that one, with its own permissions.
        if !safe || scan::owner(&self.roots, &key(&path)) != Some(root) {
            return Err(VaultError::InvalidName);
        }
        let repo = scope::is_protected(&self.roots, &path);
        if repo && !front_matter.is_empty() {
            return Err(VaultError::RepoDocument(path));
        }
        let mut lines = Vec::new();
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned());
        let has_title = front_matter
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("title"));
        let title = title.trim();
        let title_field =
            (!repo && !has_title && !title.is_empty() && stem.as_deref() != Some(title))
                .then_some(("title", title));
        for (k, v) in title_field.iter().chain(front_matter) {
            let key_ok = !k.is_empty()
                && k.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
            if !key_ok || v.contains(['\n', '\r']) {
                return Err(VaultError::InvalidName);
            }
            lines.push(format!("{k}: {v}"));
        }
        let text = if repo {
            body.to_string()
        } else if lines.is_empty() {
            eco_notes::serialize(false, body)
        } else {
            format!("---\n{}\n---\n{body}", lines.join("\n"))
        };
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        // Reserves the name, so an existing file is never replaced.
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::AlreadyExists => return Err(VaultError::Exists(path)),
            Err(e) => return Err(e.into()),
        }
        if let Err(e) = write_atomic(&path, &text) {
            let _ = fs::remove_file(&path);
            return Err(e.into());
        }
        self.reload(root, &rel);
        self.resolve_id(&path)
    }

    pub(crate) fn resolve_id(&self, path: &Path) -> Result<NoteId, VaultError> {
        self.note_at(&key(path))
            .map(|n| n.id.clone())
            .ok_or_else(|| VaultError::Io(ErrorKind::NotFound.into()))
    }

    /// Puts the block `lines` on top of a note without front matter; one that has its own is
    /// left as it is.
    pub fn add_front_matter(&mut self, id: &NoteId, lines: &str) -> Result<(), VaultError> {
        let note = self.editable(id)?;
        let (root, rel, path) = (note.root, note.rel_path.clone(), note.path().to_path_buf());
        if scope::is_protected(&self.roots, &path) {
            return Err(VaultError::RepoDocument(path));
        }
        let raw = fs::read_to_string(&path)?;
        if raw.trim_start_matches('\u{feff}').starts_with("---") {
            return Ok(());
        }
        let mut block = format!("---\n{}\n---\n", lines.trim_end());
        if raw.contains("\r\n") {
            block = block.replace('\n', "\r\n");
        }
        write_atomic(&path, &(block + &raw))?;
        self.reload(root, &rel);
        Ok(())
    }

    /// Replaces the body; the front matter on disk is kept byte for byte.
    pub fn save(&mut self, id: &NoteId, body: &str) -> Result<(), VaultError> {
        let note = self.editable(id)?;
        let (root, rel, path) = (note.root, note.rel_path.clone(), note.path().to_path_buf());
        // A file deleted outside is an error, not something to recreate without its front matter.
        let raw = fs::read_to_string(&path)?;
        let (_, old_body) = parse::split(&raw);
        let mut front = raw[..raw.len() - old_body.len()].to_string();
        let has_block = front.trim_start_matches('\u{feff}').starts_with("---");
        let repo = scope::is_protected(&self.roots, &path);
        // A repo file keeps its own line endings whoever edits it.
        let body = match raw.contains("\r\n") {
            true if repo => body.replace("\r\n", "\n").replace('\n', "\r\n"),
            _ => body.to_string(),
        };
        let text = if has_block {
            if !front.ends_with('\n') && !body.is_empty() {
                front.push_str(if repo && raw.contains("\r\n") {
                    "\r\n"
                } else {
                    "\n"
                });
            }
            front + &body
        } else if repo {
            front + &body
        } else {
            front + &eco_notes::serialize(false, &body)
        };
        if repo && text == raw {
            return Ok(());
        }
        write_atomic(&path, &text)?;
        self.reload(root, &rel);
        Ok(())
    }

    /// Deletes the file. The caller confirms first.
    pub fn delete(&mut self, id: &NoteId) -> Result<(), VaultError> {
        let note = self
            .get(id)
            .ok_or_else(|| VaultError::NotFound(id.clone()))?;
        self.writable(note.root)?;
        let path = note.path().to_path_buf();
        fs::remove_file(&path)?;
        self.remove_file(&key(&path), &mut Log::default());
        Ok(())
    }
}
