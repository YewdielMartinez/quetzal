//! OS file events, debounced. The thread that waits blocks on a channel: no timers run while
//! nothing changes.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use notify::event::ModifyKind;
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};

use crate::boards::{self, Preread};
use crate::error::VaultError;
use crate::model::{Root, RootKind};
use crate::scan::{self, key};
use crate::{reviews, scope};

/// Silence that closes a batch.
const QUIET: Duration = Duration::from_millis(150);
/// A batch never waits longer than this, even under constant writes.
const MAX_BATCH: Duration = Duration::from_secs(1);

/// Changed paths, for [`Vault::apply`](crate::Vault::apply).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Batch {
    pub paths: Vec<PathBuf>,
    /// Events were lost: re-read everything.
    pub rescan: bool,
    /// Changed boards, read here so that the index is not locked while they are.
    pub(crate) boards: Vec<(PathBuf, Preread)>,
}

enum Message {
    Event(notify::Result<Event>),
    Add(Vec<Root>),
    Stop,
}

/// Talks to a watcher blocked in another thread.
#[derive(Clone)]
pub struct WatchHandle(Sender<Message>);

impl WatchHandle {
    /// Watches more folders too. Add them to the vault first.
    pub fn add_roots(&self, roots: Vec<Root>) {
        // Fails only when the watcher is already gone.
        let _ = self.0.send(Message::Add(roots));
    }

    /// Wakes and ends the watcher.
    pub fn stop(&self) {
        // Fails only when the watcher is already gone.
        let _ = self.0.send(Message::Stop);
    }
}

/// Watches the roots of a vault. A root that does not exist yet is picked up when it appears.
/// Create it before [`Vault::open`](crate::Vault::open) to miss nothing in between: events queue
/// until read.
pub struct VaultWatcher {
    roots: Vec<Root>,
    watcher: RecommendedWatcher,
    watched: HashMap<PathBuf, RecursiveMode>,
    rx: Receiver<Message>,
    tx: Sender<Message>,
    stopped: bool,
}

impl VaultWatcher {
    pub fn new(roots: &[Root]) -> Result<Self, VaultError> {
        let (tx, rx) = channel();
        let events = tx.clone();
        let watcher = notify::recommended_watcher(move |event| {
            let _ = events.send(Message::Event(event));
        })?;
        let mut this = Self {
            roots: roots.to_vec(),
            watcher,
            watched: HashMap::new(),
            rx,
            tx,
            stopped: false,
        };
        this.arm();
        Ok(this)
    }

    pub fn watch_handle(&self) -> WatchHandle {
        WatchHandle(self.tx.clone())
    }

    /// Blocks until something relevant changes. `None` once stopped.
    pub fn next_batch(&mut self) -> Option<Batch> {
        while !self.stopped {
            let first = self.rx.recv().ok()?;
            if let Some(batch) = self.collect(first) {
                return Some(batch);
            }
        }
        None
    }

    /// [`VaultWatcher::next_batch`] giving up after `timeout` without events.
    pub fn next_batch_timeout(&mut self, timeout: Duration) -> Option<Batch> {
        let deadline = Instant::now() + timeout;
        while !self.stopped {
            let left = deadline.saturating_duration_since(Instant::now());
            let first = self.rx.recv_timeout(left).ok()?;
            if let Some(batch) = self.collect(first) {
                return Some(batch);
            }
        }
        None
    }

    /// Gathers events until a quiet gap. `None` when none of them concerns the index.
    fn collect(&mut self, first: Message) -> Option<Batch> {
        let started = Instant::now();
        let mut paths = BTreeSet::new();
        let mut rescan = false;
        // Folders that are new here: the boards inside have no event of their own.
        let mut arrived = BTreeSet::new();
        let mut message = first;
        loop {
            match message {
                Message::Add(roots) => self.roots.extend(roots),
                Message::Stop => {
                    self.stopped = true;
                    return None;
                }
                Message::Event(Ok(event)) => {
                    rescan |= event.need_rescan();
                    if matches!(event.kind, EventKind::Remove(_)) {
                        // notify drops the watch of a deleted folder; `arm` must place it again
                        // even if the folder is already back.
                        for path in &event.paths {
                            if self.watched.remove(path).is_some() {
                                let _ = self.watcher.unwatch(path);
                                paths.insert(path.clone());
                            }
                        }
                    }
                    if matches!(
                        event.kind,
                        EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_))
                    ) {
                        let new = event.paths.iter().filter(|p| p.is_dir());
                        arrived.extend(new.filter(|p| self.relevant(p)).cloned());
                    }
                    if !matches!(event.kind, EventKind::Access(_)) {
                        paths.extend(event.paths.into_iter().filter(|p| self.relevant(p)));
                    }
                }
                Message::Event(Err(_)) => rescan = true,
            }
            if started.elapsed() >= MAX_BATCH {
                break;
            }
            match self.rx.recv_timeout(QUIET) {
                Ok(next) => message = next,
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break,
            }
        }
        // Roots that appeared are reported whole; ones that vanished are reported gone.
        let armed = self.arm();
        arrived.extend(armed.iter().filter(|p| p.is_dir()).cloned());
        paths.extend(armed);
        let mut inside = Vec::new();
        for dir in &arrived {
            boards::below(dir, &mut inside);
        }
        inside.retain(|p| self.relevant(p));
        inside.extend(paths.iter().filter(|p| boards::is_board(p)).cloned());
        inside.sort();
        inside.dedup();
        let boards = inside
            .iter()
            .filter_map(|p| Some((p.clone(), boards::preread(p)?)))
            .collect();
        (rescan || !paths.is_empty()).then(|| Batch {
            paths: paths.into_iter().collect(),
            rescan,
            boards,
        })
    }

    fn relevant(&self, path: &Path) -> bool {
        // Neither is a note, but both change what the index says.
        if reviews::concerns(path) && !path.to_string_lossy().ends_with(".tmp") {
            return true;
        }
        if path.file_name().is_some_and(|n| n == ".gitignore") {
            return self
                .roots
                .iter()
                .any(|r| r.is_docs() && scan::under(&key(path), &key(&r.path)));
        }
        scan::owner(&self.roots, &key(path)).is_some_and(|i| {
            // A removed path cannot say what it was; the folder rules are the lenient ones.
            !scan::skipped_in(&self.roots[i], path, !path.is_file())
        })
    }

    /// Watches each existing root, or the closest existing ancestor of a missing one. Returns the
    /// roots whose watch started or stopped.
    fn arm(&mut self) -> Vec<PathBuf> {
        let mut changed = Vec::new();
        // Repeats because folders may appear while a watch is being placed.
        loop {
            let mut wanted: HashMap<PathBuf, RecursiveMode> = HashMap::new();
            for root in &self.roots {
                if let RootKind::ProjectDocs { extra, .. } = &root.kind {
                    if root.path.is_dir() {
                        arm_docs(&mut wanted, &root.path, extra);
                        continue;
                    }
                }
                if root.path.is_dir() {
                    wanted.insert(root.path.clone(), RecursiveMode::Recursive);
                } else if let Some(parent) = root.path.ancestors().skip(1).find(|a| a.is_dir()) {
                    wanted
                        .entry(parent.to_path_buf())
                        .or_insert(RecursiveMode::NonRecursive);
                }
            }
            if wanted == self.watched {
                return changed;
            }
            let stale: Vec<PathBuf> = self
                .watched
                .iter()
                .filter(|(path, mode)| wanted.get(*path) != Some(mode))
                .map(|(path, _)| path.clone())
                .collect();
            for path in stale {
                // Fails when the folder is gone, which already ended the watch.
                let _ = self.watcher.unwatch(&path);
                if self.watched.remove(&path) == Some(RecursiveMode::Recursive) {
                    changed.push(path);
                }
            }
            let mut failed = false;
            for (path, mode) in wanted {
                if self.watched.contains_key(&path) {
                    continue;
                }
                if self.watcher.watch(&path, mode).is_ok() {
                    if mode == RecursiveMode::Recursive {
                        changed.push(path.clone());
                    }
                    self.watched.insert(path, mode);
                } else {
                    failed = true;
                }
            }
            if failed {
                return changed;
            }
        }
    }
}

/// The project folder itself (its top files, and `docs` appearing) without what is below, then
/// each documentation folder whole, or the closest folder that exists on the way to it. Links
/// are not followed.
fn arm_docs(wanted: &mut HashMap<PathBuf, RecursiveMode>, project: &Path, extra: &[String]) {
    wanted
        .entry(project.to_path_buf())
        .or_insert(RecursiveMode::NonRecursive);
    for folder in scope::folders(extra) {
        let mut at = project.to_path_buf();
        let mut parts = folder.split('/').peekable();
        while let Some(part) = parts.next() {
            let next = at.join(part);
            let real = std::fs::symlink_metadata(&next)
                .is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink());
            if !real {
                wanted
                    .entry(at.clone())
                    .or_insert(RecursiveMode::NonRecursive);
                break;
            }
            at = next;
            if parts.peek().is_none() {
                wanted.insert(at.clone(), RecursiveMode::Recursive);
            }
        }
    }
}
