//! Threads around the index. One opens it and then waits on the watcher; another runs every write
//! in order. The UI only takes the read lock for short lookups.

use std::sync::mpsc;
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::thread;

use futures::channel::{mpsc as events, oneshot};
use quetzal_vault::{ChangeSet, Root, Vault, VaultWatcher, WatchHandle};

pub type Shared = Arc<RwLock<Vault>>;

pub fn read(vault: &Shared) -> RwLockReadGuard<'_, Vault> {
    vault.read().unwrap_or_else(PoisonError::into_inner)
}

fn write(vault: &Shared) -> RwLockWriteGuard<'_, Vault> {
    vault.write().unwrap_or_else(PoisonError::into_inner)
}

pub enum Event {
    Ready(Result<VaultService, String>),
    /// Something changed on disk.
    Changed(ChangeSet),
    Warning(String),
}

type Job = Box<dyn FnOnce() + Send>;

pub struct VaultService {
    vault: Shared,
    jobs: mpsc::Sender<Job>,
    watch: Option<WatchHandle>,
}

impl Drop for VaultService {
    fn drop(&mut self) {
        if let Some(watch) = &self.watch {
            watch.stop();
        }
    }
}

impl VaultService {
    pub fn shared(&self) -> Shared {
        self.vault.clone()
    }

    pub fn read(&self) -> RwLockReadGuard<'_, Vault> {
        read(&self.vault)
    }

    /// Runs `job` on the writer thread. Jobs run in the order they were sent. The receiver fails
    /// only if that thread is gone.
    pub fn submit<R: Send + 'static>(
        &self,
        job: impl FnOnce(&mut Vault) -> R + Send + 'static,
    ) -> oneshot::Receiver<R> {
        let (tx, rx) = oneshot::channel();
        let vault = self.vault.clone();
        // A send error drops `tx`, which the receiver reports.
        let _ = self.jobs.send(Box::new(move || {
            let result = job(&mut write(&vault));
            // Nobody waiting is fine.
            let _ = tx.send(result);
        }));
        rx
    }

    /// Mounts and watches more folders, in turn with the writes. `true` when any was new.
    pub fn mount(&self, roots: Vec<Root>) -> oneshot::Receiver<(bool, ChangeSet)> {
        let watch = self.watch.clone();
        self.submit(move |vault| {
            let (added, changes) = vault.add_roots(roots);
            let new = !added.is_empty();
            if let Some(watch) = watch.filter(|_| new) {
                watch.add_roots(added);
            }
            (new, changes)
        })
    }
}

fn writer() -> std::io::Result<mpsc::Sender<Job>> {
    let (tx, rx) = mpsc::channel::<Job>();
    thread::Builder::new()
        .name("quetzal-writer".into())
        .spawn(move || rx.into_iter().for_each(|job| job()))?;
    Ok(tx)
}

/// Opens the index in the background and keeps it current. Events arrive on the channel.
/// `roots` runs on that thread too: finding the other apps reads their databases.
pub fn start(
    roots: impl FnOnce() -> (Vec<Root>, Vec<String>) + Send + 'static,
) -> events::UnboundedReceiver<Event> {
    let (tx, rx) = events::unbounded();
    let out = tx.clone();
    let spawned = thread::Builder::new()
        .name("quetzal-vault".into())
        .spawn(move || {
            let (roots, warnings) = roots();
            for warning in warnings {
                let _ = out.unbounded_send(Event::Warning(warning));
            }
            run(roots, &out);
        });
    if let Err(e) = spawned {
        let _ = tx.unbounded_send(Event::Ready(Err(e.to_string())));
    }
    rx
}

fn run(roots: Vec<Root>, out: &events::UnboundedSender<Event>) {
    // The watcher goes first so nothing is missed while the index is read.
    let mut watcher = match VaultWatcher::new(&roots) {
        Ok(watcher) => Some(watcher),
        Err(e) => {
            let _ = out.unbounded_send(Event::Warning(format!(
                "No se vigilan los cambios en disco: {e}"
            )));
            None
        }
    };
    let opened = Vault::open(roots)
        .map_err(|e| e.to_string())
        .and_then(|vault| {
            Ok(VaultService {
                vault: Arc::new(RwLock::new(vault)),
                jobs: writer().map_err(|e| e.to_string())?,
                watch: watcher.as_ref().map(VaultWatcher::watch_handle),
            })
        });
    let shared = opened.as_ref().ok().map(VaultService::shared);
    if out.unbounded_send(Event::Ready(opened)).is_err() {
        return;
    }
    let (Some(vault), Some(watcher)) = (shared, watcher.as_mut()) else {
        return;
    };
    while let Some(batch) = watcher.next_batch() {
        let changes = write(&vault).apply(&batch);
        if !changes.is_empty() && out.unbounded_send(Event::Changed(changes)).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::executor::block_on;
    use futures::StreamExt as _;
    use quetzal_vault::RootKind;

    #[test]
    fn opens_off_thread_and_runs_writes_in_order() {
        let dir = tempfile::tempdir().unwrap();
        let roots = vec![Root::new(dir.path(), RootKind::Vault)];
        let mut events = start(move || (roots, Vec::new()));
        let Some(Event::Ready(Ok(service))) = block_on(events.next()) else {
            panic!("expected the index");
        };
        let first = service.submit(|v| v.create_note(0, "a", "", &[], "one").unwrap());
        let count = service.submit(|v| v.notes().count());
        assert_eq!(block_on(count).unwrap(), 1);
        let id = block_on(first).unwrap();
        assert_eq!(service.read().get(&id).unwrap().body(), "one");
    }
}
