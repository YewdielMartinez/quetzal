//! The index and its incremental updates.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::io::ErrorKind;
use std::ops::Bound;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::boards::{self, BoardRecord, Preread};
use crate::error::VaultError;
use crate::model::{Attachment, ChangeSet, NoteId, NoteRecord, Root, RootKind};
use crate::query::Names;
use crate::reviews::{self, Reviews};
use crate::scan::{self, key, Entry};
use crate::scope::{self, Ignores};
use crate::watcher::Batch;

/// The in-memory index. See the crate docs.
#[derive(Debug)]
pub struct Vault {
    pub(crate) roots: Vec<Root>,
    /// Files by [`scan::key`]; ordered so a folder is one range.
    pub(crate) files: BTreeMap<String, Entry>,
    dirs: BTreeSet<String>,
    ids: HashMap<NoteId, String>,
    /// Link targets by name, rebuilt after a change.
    pub(crate) names: OnceLock<Names>,
    ignores: Ignores,
    /// Links and review state of repo documents.
    pub(crate) reviews: Reviews,
    /// What was read of each board file, by the same key as `files`.
    pub(crate) boards: BTreeMap<String, BoardRecord>,
    /// Boards the watcher already read, for the batch being applied.
    pub(crate) preread: HashMap<String, Preread>,
    /// Grows with every change to what is indexed.
    revision: u64,
}

impl Vault {
    /// Scans the roots. Missing folders are empty; a root that is a file is an error.
    pub fn open(roots: Vec<Root>) -> Result<Self, VaultError> {
        if let Some(root) = roots.iter().find(|r| r.path.is_file()) {
            return Err(VaultError::Io(std::io::Error::new(
                ErrorKind::NotADirectory,
                root.path.display().to_string(),
            )));
        }
        let mut vault = Self {
            roots,
            files: BTreeMap::new(),
            dirs: BTreeSet::new(),
            ids: HashMap::new(),
            names: OnceLock::new(),
            ignores: Ignores::default(),
            reviews: Reviews::default(),
            boards: BTreeMap::new(),
            preread: HashMap::new(),
            revision: 0,
        };
        vault.resync();
        Ok(vault)
    }

    /// A number that changes whenever a note, attachment or board of the index does: what is
    /// derived from the index stays good while it is the same.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn roots(&self) -> &[Root] {
        &self.roots
    }

    /// Mounts more folders after opening; the ones already mounted and files are ignored. The
    /// new ones go last, so the root numbers of the notes stay. Returns what was added.
    pub fn add_roots(&mut self, roots: Vec<Root>) -> (Vec<Root>, ChangeSet) {
        let mut added = Vec::new();
        for root in roots {
            let new = key(&root.path);
            let repeated = |r: &Root| key(&r.path) == new && r.is_docs() == root.is_docs();
            if !root.path.is_file() && !self.roots.iter().any(repeated) {
                self.roots.push(root.clone());
                added.push(root);
            }
        }
        let changes = if added.is_empty() {
            ChangeSet::default()
        } else {
            self.resync()
        };
        (added, changes)
    }

    /// Every note, ordered by path.
    pub fn notes(&self) -> impl Iterator<Item = &NoteRecord> {
        self.files.values().filter_map(|e| match e {
            Entry::Note { record, .. } => Some(record.as_ref()),
            Entry::File(_) => None,
        })
    }

    pub fn attachments(&self) -> impl Iterator<Item = &Attachment> {
        self.files.values().filter_map(|e| match e {
            Entry::File(file) => Some(file),
            Entry::Note { .. } => None,
        })
    }

    pub fn get(&self, id: &NoteId) -> Option<&NoteRecord> {
        self.note_at(self.ids.get(id)?)
    }

    pub(crate) fn note_at(&self, file_key: &str) -> Option<&NoteRecord> {
        match self.files.get(file_key)? {
            Entry::Note { record, .. } => Some(record),
            Entry::File(_) => None,
        }
    }

    pub(crate) fn is_lossy(&self, id: &NoteId) -> bool {
        matches!(
            self.ids.get(id).and_then(|k| self.files.get(k)),
            Some(Entry::Note { lossy: true, .. })
        )
    }

    /// Applies a watcher batch.
    pub fn apply(&mut self, batch: &Batch) -> ChangeSet {
        self.preread = batch
            .boards
            .iter()
            .map(|(path, board)| (key(path), board.clone()))
            .collect();
        let changes = if batch.rescan {
            self.resync()
        } else {
            self.apply_changes(&batch.paths)
        };
        self.preread.clear();
        changes
    }

    /// Brings the index up to date for paths that were created, changed, renamed or removed.
    /// A directory already known is compared one level deep (deeper changes have their own
    /// events); a new one is read whole. Paths outside the roots or skipped are ignored.
    pub fn apply_changes(&mut self, paths: &[PathBuf]) -> ChangeSet {
        let mut log = Log::default();
        let mut reread = BTreeSet::new();
        let mut reviews = false;
        for path in paths {
            reviews |= reviews::concerns(path);
            let path_key = key(path);
            let gitignore = path.file_name().is_some_and(|n| n == ".gitignore");
            for (index, root) in self.roots.iter().enumerate() {
                let RootKind::ProjectDocs { extra, .. } = &root.kind else {
                    continue;
                };
                let project = key(&root.path);
                let inside = scan::under(&path_key, &project);
                let rules = gitignore
                    && path
                        .parent()
                        .is_some_and(|dir| inside || scan::under(&project, &key(dir)));
                // A folder above an extra one changes it whole.
                if rules || (inside && scope::leads_to(extra, scope::relative(&path_key, &project)))
                {
                    reread.insert(index);
                }
            }
            if !gitignore {
                self.update_path(path, &mut log);
            }
        }
        if !reread.is_empty() {
            self.ignores.clear();
            for index in reread {
                self.resync_root(index, &mut log);
            }
        }
        let mut changes = self.finish(log);
        if reviews {
            self.reload_reviews(&mut changes);
        }
        changes
    }

    /// Reads the review files again; the documents whose data changed count as updated.
    fn reload_reviews(&mut self, changes: &mut ChangeSet) {
        let new = Reviews::load(&self.roots);
        for doc in self.reviews.differences(&new) {
            if let Some(note) = self.note_at(&doc) {
                let id = note.id.clone();
                if !changes.added.contains(&id) && !changes.updated.contains(&id) {
                    changes.updated.push(id);
                }
            }
        }
        changes.updated.sort();
        self.reviews = new;
    }

    /// Re-reads one root, for when what it includes changed.
    fn resync_root(&mut self, index: usize, log: &mut Log) {
        let root = self.roots[index].path.clone();
        let prefix = format!("{}/", key(&root));
        let old: Vec<String> = self
            .files
            .range(prefix.clone()..)
            .take_while(|(k, _)| k.starts_with(&prefix))
            .filter(|(_, entry)| entry.root() == index)
            .map(|(k, _)| k.clone())
            .collect();
        let mut seen = BTreeSet::new();
        if root.is_dir() {
            self.walk(index, &root, "", &mut seen, log);
        }
        for gone in old.iter().filter(|k| !seen.contains(*k)) {
            self.remove_file(gone, log);
        }
    }

    /// Re-reads every root; for when events were lost.
    pub fn resync(&mut self) -> ChangeSet {
        let mut log = Log::default();
        let old: Vec<String> = self.files.keys().cloned().collect();
        self.dirs.clear();
        self.ignores.clear();
        let mut seen = BTreeSet::new();
        for index in 0..self.roots.len() {
            let path = self.roots[index].path.clone();
            // The same folder twice is read once; documentation and notes of it are not the same.
            let docs = self.roots[index].is_docs();
            let repeated = self.roots[..index]
                .iter()
                .any(|r| r.is_docs() == docs && key(&r.path) == key(&path));
            if path.is_dir() && !repeated {
                self.walk(index, &path, "", &mut seen, &mut log);
            }
        }
        for gone in old.iter().filter(|k| !seen.contains(*k)) {
            self.remove_file(gone, &mut log);
        }
        let mut changes = self.finish(log);
        self.reload_reviews(&mut changes);
        changes
    }

    fn finish(&mut self, log: Log) -> ChangeSet {
        let mut set = ChangeSet {
            attachments_changed: log.attachments,
            ..ChangeSet::default()
        };
        // Compares each touched id before and after, so a rewrite of the same file is nothing.
        for (id, before) in log.before {
            match (before, self.get(&id)) {
                (None, Some(_)) => set.added.push(id),
                (Some(_), None) => set.removed.push(id),
                (Some(old), Some(new)) => {
                    if old.doc != new.doc || old.front_matter != new.front_matter {
                        set.updated.push(id);
                    }
                }
                (None, None) => {}
            }
        }
        set.added.sort();
        set.updated.sort();
        set.removed.sort();
        set
    }

    /// Reads the folder `dir` of root `index` (`rel` relative to it) and everything below.
    fn walk(
        &mut self,
        index: usize,
        dir: &Path,
        rel: &str,
        seen: &mut BTreeSet<String>,
        log: &mut Log,
    ) {
        self.dirs.insert(key(dir));
        for (path, is_dir) in scan::children(&self.roots, index, dir, &mut self.ignores) {
            let child = join_rel(rel, &path);
            if is_dir {
                self.walk(index, &path, &child, seen, log);
            } else {
                self.load_file(index, &child, log);
                seen.insert(key(&path));
            }
        }
    }

    fn update_path(&mut self, path: &Path, log: &mut Log) {
        let path_key = key(path);
        let Some(index) = scan::owner(&self.roots, &path_key) else {
            return;
        };
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) if !meta.file_type().is_symlink() => meta,
            Err(e) if !matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => return,
            _ => return self.remove_tree(&path_key, log),
        };
        let root = &self.roots[index];
        if scan::skipped_in(root, path, meta.is_dir()) {
            return;
        }
        // The event may carry an old casing (`A.md` after renaming to `a.md`).
        let (Ok(real), Ok(real_root)) = (fs::canonicalize(path), fs::canonicalize(&root.path))
        else {
            return;
        };
        let Ok(rel) = real.strip_prefix(&real_root) else {
            return;
        };
        let rel = scan::rel_string(rel);
        let path = if rel.is_empty() {
            root.path.clone()
        } else {
            root.path.join(rel.split('/').collect::<PathBuf>())
        };
        let path_key = key(&path);
        let docs = self.roots[index].is_docs();
        if docs {
            // The real path may lead out of the documentation through a link.
            if !scan::belongs(&self.roots, index, &path, meta.is_dir()) {
                return;
            }
            let project = self.roots[index].path.clone();
            if self.ignores.ignored(&project, &path, meta.is_dir()) {
                return self.remove_tree(&path_key, log);
            }
        }
        // A file may have replaced a folder of the same name, or the other way round.
        if !meta.is_dir() {
            if self.dirs.contains(&path_key) {
                self.remove_tree(&path_key, log);
            }
            self.load_file(index, &rel, log);
            return;
        }
        self.remove_file(&path_key, log);
        if self.dirs.contains(&path_key) {
            self.sync_dir(index, &path, &rel, log);
        } else {
            self.walk(index, &path, &rel, &mut BTreeSet::new(), log);
        }
    }

    fn sync_dir(&mut self, index: usize, dir: &Path, rel: &str, log: &mut Log) {
        let dir_key = key(dir);
        let mut present = BTreeSet::new();
        for (path, is_dir) in scan::children(&self.roots, index, dir, &mut self.ignores) {
            let child_key = key(&path);
            let child = join_rel(rel, &path);
            present.insert(child_key.clone());
            if is_dir {
                if !self.dirs.contains(&child_key) {
                    self.walk(index, &path, &child, &mut BTreeSet::new(), log);
                }
                continue;
            }
            let disk = fs::metadata(&path)
                .ok()
                .map(|m| (m.modified().ok(), m.len()));
            let known = self.files.get(&child_key).map(|e| {
                let (mtime, len) = e.stamp();
                (Some(mtime), len)
            });
            if disk != known {
                self.load_file(index, &child, log);
            }
        }
        let prefix = format!("{dir_key}/");
        let gone: BTreeSet<String> = self
            .files
            .range(prefix.clone()..)
            .map(|(k, _)| k)
            .take_while(|k| k.starts_with(&prefix))
            .chain(
                self.dirs
                    .range(prefix.clone()..)
                    .take_while(|k| k.starts_with(&prefix)),
            )
            .filter_map(|k| {
                let name = k[prefix.len()..].split('/').next()?;
                let child = format!("{prefix}{name}");
                // Folders owned by a nested root are not listed here but must stay.
                (!present.contains(&child) && scan::owner(&self.roots, &child) == Some(index))
                    .then_some(child)
            })
            .collect();
        for child in gone {
            self.remove_tree(&child, log);
        }
    }

    pub(crate) fn load_file(&mut self, index: usize, rel: &str, log: &mut Log) {
        // An unreadable file (still being written, locked) keeps its old entry: another event
        // follows.
        let Ok(entry) = scan::load(&self.roots, index, rel) else {
            return;
        };
        let path = self.roots[index]
            .path
            .join(rel.split('/').collect::<PathBuf>());
        let file_key = key(&path);
        let same = match (&entry, self.files.get(&file_key)) {
            (Entry::Note { record: new, .. }, Some(Entry::Note { record: old, .. })) => {
                (old.id == new.id && old.doc == new.doc)
                    && (old.front_matter == new.front_matter && old.project == new.project)
            }
            (Entry::File(new), Some(Entry::File(old))) => old == new,
            _ => false,
        };
        self.revision += u64::from(!same);
        match &entry {
            Entry::Note { record, .. } => {
                log.touch(&record.id, self.get(&record.id));
                if let Some(old) = self.note_at(&file_key).filter(|o| o.id != record.id) {
                    log.touch(&old.id, Some(old));
                    let old = old.id.clone();
                    self.ids.remove(&old);
                }
                self.ids.insert(record.id.clone(), file_key.clone());
                self.names = OnceLock::new();
            }
            Entry::File(file) => {
                if !matches!(self.files.get(&file_key), Some(Entry::File(old)) if old == file) {
                    log.attachments = true;
                    self.names = OnceLock::new();
                }
                if boards::is_board(&file.path) {
                    self.load_board(&file_key, file);
                }
            }
        }
        self.files.insert(file_key, entry);
    }

    pub(crate) fn remove_file(&mut self, file_key: &str, log: &mut Log) {
        self.revision += u64::from(self.files.contains_key(file_key));
        match self.files.remove(file_key) {
            Some(Entry::Note { record, .. }) => {
                log.touch(&record.id, Some(&record));
                self.ids.remove(&record.id);
                self.names = OnceLock::new();
            }
            Some(Entry::File(_)) => {
                self.boards.remove(file_key);
                log.attachments = true;
                self.names = OnceLock::new();
            }
            None => {}
        }
    }

    /// Removes a file, or a folder with everything inside.
    fn remove_tree(&mut self, path_key: &str, log: &mut Log) {
        self.remove_file(path_key, log);
        let prefix = format!("{path_key}/");
        let inside: Vec<String> = self
            .files
            .range((Bound::Included(prefix.clone()), Bound::Unbounded))
            .map(|(k, _)| k.clone())
            .take_while(|k| k.starts_with(&prefix))
            .collect();
        for k in inside {
            self.remove_file(&k, log);
        }
        self.dirs.retain(|d| !scan::under(d, path_key));
    }
}

fn join_rel(rel: &str, path: &Path) -> String {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default();
    if rel.is_empty() {
        name.into_owned()
    } else {
        format!("{rel}/{name}")
    }
}

/// The state of every touched note before an update.
#[derive(Default)]
pub(crate) struct Log {
    before: HashMap<NoteId, Option<NoteRecord>>,
    attachments: bool,
}

impl Log {
    fn touch(&mut self, id: &NoteId, current: Option<&NoteRecord>) {
        self.before
            .entry(id.clone())
            .or_insert_with(|| current.cloned());
    }
}
