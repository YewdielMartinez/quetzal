//! Taking back the tasks of "Convertir en tareas" when the step that linked them is undone, and
//! creating them again when it is redone. A task goes only while its file is exactly as it was
//! created and nothing that stays waits for it.
//!
//! Both run on the writer thread of the folder, in the order they were asked for, under the lock
//! every task write takes.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use eco_tasks::Task;
use gpui::Context;

use crate::app::QuetzalApp;
use crate::tasks::open::checked_dir;

/// What one conversion created.
pub struct Conversion {
    vault: PathBuf,
    project: Option<PathBuf>,
    dir: PathBuf,
    made: Mutex<Vec<Made>>,
}

struct Made {
    id: String,
    title: String,
    path: PathBuf,
    /// The file as it was created; without it the task is never removed.
    text: Option<String>,
    /// Gone by an undo, so a redo writes it again.
    removed: bool,
}

#[derive(Default)]
struct Removed {
    paths: Vec<PathBuf>,
    changed: usize,
    blocking: usize,
    failed: usize,
}

#[derive(Default)]
struct Restored {
    paths: Vec<PathBuf>,
    taken: usize,
}

/// The Markdown files of a folder.
fn files(dir: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("md"))
            && path.is_file()
        {
            found.push(path);
        }
    }
    Ok(found)
}

fn text_of(path: &Path) -> io::Result<String> {
    fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// Whether some other file of the folder holds the task `id`: it was renamed or copied.
fn elsewhere(dir: &Path, path: &Path, id: &str) -> bool {
    let holds = |other: &PathBuf| {
        other != path
            && text_of(other).is_ok_and(|text| {
                eco_tasks::parse_task(other, &text)
                    .is_ok_and(|t| t.is_some_and(|t| t.id.as_str() == id))
            })
    };
    files(dir).is_ok_and(|all| all.iter().any(holds))
}

/// Takes out of `go` the tasks that something staying waits for, until none is left: a task that
/// stays keeps its own blockers too. An error means it cannot be known.
fn keep_blockers(dir: &Path, made: &[Made], go: &mut Vec<usize>) -> io::Result<usize> {
    let mut others = Vec::new();
    for path in files(dir)? {
        let text = text_of(&path)?;
        others.push((path, text));
    }
    let mut kept = 0;
    loop {
        let going: Vec<&Path> = go.iter().map(|&i| made[i].path.as_path()).collect();
        let mut waited = Vec::new();
        for (path, text) in others.iter().filter(|o| !going.contains(&o.0.as_path())) {
            match eco_tasks::parse_task(path, text) {
                Ok(Some(task)) => {
                    waited.extend(task.blocked_by.iter().map(|r| eco_tasks::reference_name(r)))
                }
                Ok(None) => {}
                // A broken task: any mention of the name counts.
                Err(_) => {
                    let text = text.to_lowercase();
                    waited.extend(
                        go.iter()
                            .map(|&i| made[i].title.to_lowercase())
                            .filter(|title| text.contains(title)),
                    );
                }
            }
        }
        let before = go.len();
        go.retain(|&i| {
            let (id, title) = (&made[i].id, made[i].title.to_lowercase());
            !waited.iter().any(|w| w == id || *w == title)
        });
        if go.len() == before {
            return Ok(kept);
        }
        kept += before - go.len();
    }
}

impl Conversion {
    /// Reads what was just created. On the writer thread, right after writing it.
    pub(super) fn of(vault: PathBuf, project: Option<PathBuf>, written: &[Task]) -> Self {
        let made = written
            .iter()
            .map(|t| Made {
                id: t.id.to_string(),
                title: t.title.clone(),
                path: t.path.clone(),
                text: fs::read_to_string(&t.path).ok(),
                removed: false,
            })
            .collect();
        let dir = written
            .first()
            .and_then(|t| t.path.parent())
            .map(Path::to_path_buf)
            .unwrap_or_default();
        Self {
            vault,
            project,
            dir,
            made: Mutex::new(made),
        }
    }

    /// `unsaved` are files with text typed and not written yet: they have changed too.
    fn remove(&self, recycle: fn(&Path) -> io::Result<()>, unsaved: &[PathBuf]) -> Removed {
        let mut made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        let mut out = Removed::default();
        let there = made.iter().filter(|m| !m.removed).count();
        if there == 0 {
            return out;
        }
        let lock = checked_dir(&self.vault, self.project.as_deref())
            .ok()
            .and_then(|_| eco_tasks::lock_file(&self.dir, eco_tasks::LOCK_FILE).ok());
        let Some(_lock) = lock else {
            out.failed = there;
            return out;
        };
        let mut go = Vec::new();
        for (i, task) in made.iter().enumerate().filter(|(_, m)| !m.removed) {
            match fs::read(&task.path) {
                Ok(now)
                    if task.text.as_ref().is_some_and(|t| t.as_bytes() == now)
                        && !unsaved
                            .iter()
                            .any(|p| crate::settings::same_folder(p, &task.path)) =>
                {
                    go.push(i);
                }
                // Deleted by hand: there is nothing to keep or remove.
                Err(e)
                    if e.kind() == io::ErrorKind::NotFound
                        && !elsewhere(&self.dir, &task.path, &task.id) => {}
                _ => out.changed += 1,
            }
        }
        match keep_blockers(&self.dir, &made, &mut go) {
            Ok(kept) => out.blocking = kept,
            Err(_) => {
                out.failed = go.len();
                return out;
            }
        }
        for i in go {
            let task = &mut made[i];
            // Once more, right before it goes.
            let same = fs::read(&task.path)
                .is_ok_and(|now| task.text.as_ref().is_some_and(|t| t.as_bytes() == now));
            if !same {
                out.changed += 1;
            } else if recycle(&task.path).is_ok() {
                task.removed = true;
                out.paths.push(task.path.clone());
            } else {
                out.failed += 1;
            }
        }
        out
    }

    /// Writes again what [`Conversion::remove`] took, never over a file that exists.
    fn restore(&self) -> Restored {
        let mut made = self.made.lock().unwrap_or_else(PoisonError::into_inner);
        let mut out = Restored::default();
        let gone = made.iter().filter(|m| m.removed).count();
        if gone == 0 {
            return out;
        }
        let lock = checked_dir(&self.vault, self.project.as_deref())
            .ok()
            .and_then(|_| {
                fs::create_dir_all(&self.dir).ok()?;
                eco_tasks::lock_file(&self.dir, eco_tasks::LOCK_FILE).ok()
            });
        let Some(_lock) = lock else {
            out.taken = gone;
            return out;
        };
        for task in made.iter_mut().filter(|m| m.removed) {
            let Some(text) = &task.text else {
                continue;
            };
            let back = fs::read(&task.path).is_ok_and(|now| now == text.as_bytes())
                || (!elsewhere(&self.dir, &task.path, &task.id)
                    && eco_tasks::create_new_file(&task.path, text).is_ok());
            if back {
                task.removed = false;
                out.paths.push(task.path.clone());
            } else {
                out.taken += 1;
            }
        }
        out
    }
}

fn counted(n: usize, one: &str, many: &str) -> Option<String> {
    match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        n => Some(format!("{n} {many}")),
    }
}

impl Removed {
    /// What to say when something stayed.
    fn notice(&self) -> Option<String> {
        let kept = self.changed + self.blocking + self.failed;
        let why: Vec<String> = [
            (
                self.changed,
                "cambió desde que se creó",
                "cambiaron desde que se crearon",
            ),
            (self.blocking, "bloquea otra tarea", "bloquean otras tareas"),
            (
                self.failed,
                "no se pudo mover a la papelera",
                "no se pudieron mover a la papelera",
            ),
        ]
        .into_iter()
        // A single task needs no count of its own.
        .filter_map(|(n, one, many)| match kept {
            1 => (n == 1).then(|| one.to_string()),
            _ => counted(n, one, many),
        })
        .collect();
        let start = match kept {
            0 => return None,
            1 => "Se conservó 1 tarea".to_string(),
            n => format!("Se conservaron {n} tareas"),
        };
        Some(format!("{start}: {}.", why.join(", ")))
    }
}

impl QuetzalApp {
    /// The step that linked these tasks was undone.
    pub(crate) fn unconvert(&mut self, done: Arc<Conversion>, cx: &mut Context<Self>) {
        let unsaved: Vec<PathBuf> = self
            .tabs
            .items()
            .iter()
            .filter(|t| t.doc.dirty)
            .map(|t| t.path.clone())
            .collect();
        let recycle = self.canvas.recycle;
        let dir = done.dir.clone();
        let job = self
            .tasks
            .writers
            .run(&dir, move |_| done.remove(recycle, &unsaved));
        cx.spawn(async move |this, cx| {
            let result = job.await;
            // A failed update means the window is gone.
            let _ = this.update(cx, |app, cx| match result {
                Ok(removed) => {
                    if let Some(notice) = removed.notice() {
                        app.notify_user(notice, cx);
                    }
                    if !removed.paths.is_empty() {
                        app.index_written(removed.paths, cx);
                    }
                }
                Err(_) => app.notify_user("No se pudieron quitar las tareas", cx),
            });
        })
        .detach();
    }

    /// The step was done again.
    pub(crate) fn reconvert(&mut self, done: Arc<Conversion>, cx: &mut Context<Self>) {
        let dir = done.dir.clone();
        let job = self.tasks.writers.run(&dir, move |_| done.restore());
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |app, cx| match result {
                Ok(restored) => {
                    let taken = counted(
                        restored.taken,
                        "tarea no se volvió a crear",
                        "tareas no se volvieron a crear",
                    );
                    if let Some(taken) = taken {
                        app.notify_user(format!("{taken}: su archivo ya está ocupado."), cx);
                    }
                    if !restored.paths.is_empty() {
                        app.index_written(restored.paths, cx);
                    }
                }
                Err(_) => app.notify_user("No se pudieron volver a crear las tareas", cx),
            });
        })
        .detach();
    }
}
