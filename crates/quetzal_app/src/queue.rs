//! Notes acknowledged before the vault was ready. They are on disk before the sender hears "ok"
//! and leave only once written, so closing early or a vault that fails to open loses nothing.

use std::io;
use std::path::{Path, PathBuf};

use crate::eco::Draft;

const FILE: &str = "pending-notes.json";
/// Notes that may wait at once.
pub const LIMIT: usize = 64;

struct Pending {
    id: u64,
    draft: Draft,
    /// A write of it is on its way.
    taken: bool,
}

pub struct SaveQueue {
    path: PathBuf,
    items: Vec<Pending>,
    next: u64,
}

impl SaveQueue {
    /// Reads what an earlier run left. A damaged file is moved aside and reported.
    pub fn open(data_dir: &Path) -> (Self, Option<String>) {
        let mut queue = Self {
            path: data_dir.join(FILE),
            items: Vec::new(),
            next: 0,
        };
        let warning = match std::fs::read(&queue.path) {
            Ok(bytes) => match serde_json::from_slice::<Vec<Draft>>(&bytes) {
                Ok(drafts) => {
                    drafts.into_iter().for_each(|d| queue.add(d));
                    None
                }
                Err(e) => {
                    // Best effort: the warning is reported either way.
                    let _ = std::fs::rename(&queue.path, data_dir.join("pending-notes.json.bad"));
                    Some(format!("Notas en cola dañadas: {e}"))
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => Some(format!("No se leyeron las notas en cola: {e}")),
        };
        (queue, warning)
    }

    fn add(&mut self, draft: Draft) {
        self.next += 1;
        self.items.push(Pending {
            id: self.next,
            draft,
            taken: false,
        });
    }

    /// Keeps `draft` for later. An error means it was not kept.
    pub fn push(&mut self, draft: Draft) -> Result<(), String> {
        if self.items.len() >= LIMIT {
            return Err("la cola de Quetzal está llena".into());
        }
        self.add(draft);
        self.store().map_err(|e| {
            self.items.pop();
            format!("no se pudo poner en cola: {e}")
        })
    }

    /// The notes to write now; each is handed out once until [`SaveQueue::failed`].
    pub fn take(&mut self) -> Vec<(u64, Draft)> {
        self.items
            .iter_mut()
            .filter(|p| !p.taken)
            .map(|p| {
                p.taken = true;
                (p.id, p.draft.clone())
            })
            .collect()
    }

    pub fn written(&mut self, id: u64) {
        self.items.retain(|p| p.id != id);
        // A stale file only means the note is written again, under another name.
        let _ = self.store();
    }

    /// Stays for the next try.
    pub fn failed(&mut self, id: u64) {
        if let Some(pending) = self.items.iter_mut().find(|p| p.id == id) {
            pending.taken = false;
        }
    }

    fn store(&self) -> io::Result<()> {
        if self.items.is_empty() {
            return match std::fs::remove_file(&self.path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        let drafts: Vec<&Draft> = self.items.iter().map(|p| &p.draft).collect();
        let tmp = self.path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(&drafts)?)?;
        std::fs::rename(&tmp, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(title: &str) -> Draft {
        Draft {
            project: None,
            title: title.into(),
            body: "b".into(),
            front_matter: Default::default(),
            task: None,
        }
    }

    fn titles(taken: &[(u64, Draft)]) -> Vec<&str> {
        taken.iter().map(|(_, d)| d.title.as_str()).collect()
    }

    #[test]
    fn a_queued_note_survives_a_restart_until_it_is_written() {
        let dir = tempfile::tempdir().unwrap();
        let (mut queue, _) = SaveQueue::open(dir.path());
        queue.push(draft("a")).unwrap();
        queue.push(draft("b")).unwrap();
        let taken = queue.take();
        assert_eq!(titles(&taken), ["a", "b"]);
        assert!(queue.take().is_empty());
        queue.written(taken[0].0);
        queue.failed(taken[1].0);
        assert_eq!(titles(&queue.take()), ["b"]);

        let (mut again, warning) = SaveQueue::open(dir.path());
        assert!(warning.is_none());
        let taken = again.take();
        assert_eq!(titles(&taken), ["b"]);
        again.written(taken[0].0);
        assert!(!dir.path().join(FILE).exists());
    }

    #[test]
    fn the_queue_is_bounded_and_refuses_what_it_cannot_keep() {
        let dir = tempfile::tempdir().unwrap();
        let (mut queue, _) = SaveQueue::open(dir.path());
        for _ in 0..LIMIT {
            queue.push(draft("a")).unwrap();
        }
        assert!(queue.push(draft("z")).is_err());

        let (mut nowhere, _) = SaveQueue::open(&dir.path().join("missing"));
        assert!(nowhere.push(draft("a")).is_err());
        assert!(nowhere.take().is_empty());
    }
}
