//! Task writes off the UI thread. One thread and one [`TaskStore`] per folder: writes of a folder
//! run in order and the store keeps its read cache. An idle thread only waits on its channel.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;

use eco_tasks::TaskStore;
use futures::channel::oneshot;

type Job = Box<dyn FnOnce(&TaskStore) + Send>;

#[derive(Default)]
pub struct Writers(HashMap<PathBuf, mpsc::Sender<Job>>);

impl Writers {
    /// Runs `job` after every write already sent for `dir`. The receiver fails only when the
    /// thread could not start or is gone.
    pub fn run<R: Send + 'static>(
        &mut self,
        dir: &Path,
        job: impl FnOnce(&TaskStore) -> R + Send + 'static,
    ) -> oneshot::Receiver<R> {
        let (done, result) = oneshot::channel();
        let sender = self.0.entry(dir.to_path_buf()).or_insert_with(|| {
            let (sender, jobs) = mpsc::channel::<Job>();
            let store = TaskStore::open(dir);
            // Without the thread the jobs are dropped, which the receivers report.
            let _ = thread::Builder::new()
                .name("quetzal-tasks".into())
                .spawn(move || jobs.into_iter().for_each(|job| job(&store)));
            sender
        });
        let _ = sender.send(Box::new(move |store| {
            // Nobody waiting is fine.
            let _ = done.send(job(store));
        }));
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_tasks::{Actor, NewTask};
    use futures::executor::block_on;

    #[test]
    fn writes_of_one_folder_run_in_order_on_one_store() {
        let dir = tempfile::tempdir().unwrap();
        let mut writers = Writers::default();
        let create = writers.run(dir.path(), |store| {
            let new = NewTask {
                title: "a".into(),
                ..NewTask::default()
            };
            store.create(vec![new], &Actor::User, "2026-12-24T10:00:00Z")
        });
        let count = writers.run(dir.path(), |store| store.list().tasks.len());
        assert_eq!(block_on(count).unwrap(), 1);
        assert_eq!(block_on(create).unwrap().unwrap().len(), 1);
    }
}
