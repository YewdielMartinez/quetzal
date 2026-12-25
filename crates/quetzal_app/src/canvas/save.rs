//! Writing the board: after a pause, when leaving, and what to do when the file changed under
//! unsaved changes.

use std::borrow::Cow;
use std::sync::Arc;

use eco_canvas::{CanvasError, Command, Scene};
use gpui::{AppContext as _, Context};

use super::store::{self, Disk, WriteError};
use super::{CanvasEvent, CanvasView};
use crate::app::Conversion;

/// The scene as it is written: without the pictures nothing names.
fn for_disk(scene: &Scene) -> Cow<'_, Scene> {
    if scene.unused_files().is_empty() {
        return Cow::Borrowed(scene);
    }
    let mut copy = scene.clone();
    copy.drop_unused_files();
    Cow::Owned(copy)
}

impl CanvasView {
    /// Leaving the screen: what is half done ends, and it is written without waiting the pause.
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        self.save_now(cx);
    }

    /// Restarts the pause: one pending wait per burst of changes.
    pub(super) fn schedule_save(&mut self, cx: &mut Context<Self>) {
        if self.conflict {
            return;
        }
        let pause = self.autosave;
        self.save_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(pause).await;
            let _ = this.update(cx, |view, cx| view.save_now(cx));
        }));
    }

    /// Writes off the UI thread what is not written yet.
    pub fn save_now(&mut self, cx: &mut Context<Self>) {
        self.save_timer = None;
        // One write at a time: the one running looks again when it ends. Half a gesture is not
        // written; its end schedules this again.
        if self.saving || self.conflict || self.ui.busy() || !self.is_dirty() {
            return;
        }
        let Some(board) = &self.board else {
            return;
        };
        let mut scene = board.editor.scene().clone();
        let (disk, revision) = (board.disk.clone(), board.editor.revision());
        let writer = disk.clone();
        let work = cx.background_spawn(async move {
            // Only from the copy: redo still finds its picture.
            scene.drop_unused_files();
            writer.write(&scene, revision)
        });
        self.saving = true;
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |view, cx| view.saved(&disk, revision, result, cx));
        })
        .detach();
        cx.notify();
    }

    /// Ties elements to the tasks just created for them, as one undo step, and writes without
    /// waiting. `false` when the board cannot be changed; if it cannot be written it says so.
    /// Undoing that step also takes back `created`.
    pub fn link_tasks(
        &mut self,
        commands: Vec<Command>,
        created: Arc<Conversion>,
        cx: &mut Context<Self>,
    ) -> bool {
        let applied = self.edit(cx, |editor| {
            let before = editor.undo_step();
            editor.apply(Command::Batch(commands))?;
            Ok::<_, CanvasError>(editor.undo_step().filter(|&s| Some(s) != before))
        });
        let Some(Ok(step)) = applied else {
            return false;
        };
        if let (Some(board), Some(step)) = (&mut self.board, step) {
            board.conversions.push((step, created));
        }
        self.linking = self.board.as_ref().map(|b| b.editor.revision());
        self.save_now(cx);
        true
    }

    /// The write failed: the user must know the tasks exist all the same.
    fn lost_links(&mut self, cx: &mut Context<Self>) {
        if self.linking.take().is_some() {
            cx.emit(CanvasEvent::Notice(
                "Las tareas ya se crearon, pero sus enlaces no se pudieron guardar en la pizarra."
                    .into(),
            ));
        }
    }

    fn saved(
        &mut self,
        disk: &Arc<Disk>,
        revision: u64,
        result: Result<(), WriteError>,
        cx: &mut Context<Self>,
    ) {
        self.saving = false;
        cx.notify();
        let ours = self.board.as_mut().filter(|b| Arc::ptr_eq(&b.disk, disk));
        match (ours, result) {
            (Some(board), Ok(())) => {
                board.saved = board.saved.max(revision);
                if self.linking.is_some_and(|wanted| wanted <= revision) {
                    self.linking = None;
                }
            }
            (Some(_), Err(WriteError::Changed)) => {
                self.conflict = true;
                self.save_timer = None;
                self.lost_links(cx);
                return;
            }
            // Tried again with the next change.
            (Some(_), Err(WriteError::Other(e))) => {
                cx.emit(CanvasEvent::Notice(format!(
                    "No se pudo guardar la pizarra: {e}"
                )));
                self.lost_links(cx);
                return;
            }
            // Another board is open now.
            (None, _) => {}
        }
        if !self.is_dirty() {
            // A change on disk that arrived during the write was not looked at.
            self.check_disk(cx);
        } else if self.save_timer.is_none() {
            self.schedule_save(cx);
        }
    }

    /// Writes now and waits, for leaving the board for good. What cannot go into its file is kept
    /// next to it; `false` only if not even that could be written.
    pub fn flush(&mut self, cx: &mut Context<Self>) -> bool {
        self.settle(cx);
        self.save_timer = None;
        if !self.is_dirty() {
            return true;
        }
        let Some(board) = &mut self.board else {
            return true;
        };
        let revision = board.editor.revision();
        let scene = for_disk(board.editor.scene());
        let written = if self.conflict {
            Err(WriteError::Changed)
        } else {
            board.disk.write(&scene, revision)
        };
        let failure = match written {
            Ok(()) => None,
            Err(e) => match store::keep_copy(&board.disk.path, &scene) {
                Ok(copy) => {
                    cx.emit(CanvasEvent::Notice(format!(
                        "La pizarra cambió en disco: tus cambios quedaron en «{}»",
                        store::name_of(&copy)
                    )));
                    None
                }
                Err(copy) => Some(match e {
                    WriteError::Changed => copy,
                    WriteError::Other(e) => e,
                }),
            },
        };
        match failure {
            None => {
                board.saved = revision;
                self.conflict = false;
                cx.notify();
                true
            }
            Some(e) => {
                cx.emit(CanvasEvent::Notice(format!(
                    "No se pudo guardar la pizarra: {e}"
                )));
                false
            }
        }
    }

    /// Settles a conflict: `mine` overwrites the file, otherwise the file is shown.
    pub fn resolve_conflict(&mut self, mine: bool, cx: &mut Context<Self>) {
        if !self.conflict || self.saving {
            return;
        }
        self.settle(cx);
        if !mine {
            self.load(Some(self.camera), cx);
            return;
        }
        let Some(board) = &self.board else {
            return;
        };
        let mut scene = board.editor.scene().clone();
        let (disk, revision) = (board.disk.clone(), board.editor.revision());
        let writer = disk.clone();
        let work = cx.background_spawn(async move {
            scene.drop_unused_files();
            writer.overwrite(&scene, revision)
        });
        self.saving = true;
        self.conflict = false;
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |view, cx| {
                let failed = result.is_err();
                view.saved(&disk, revision, result, cx);
                // The banner stays until the changes are in the file.
                view.conflict |= failed;
            });
        })
        .detach();
        cx.notify();
    }
}
