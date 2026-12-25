//! Reading a board off the UI thread, and reading it again when it changes on disk.

use std::path::Path;
use std::sync::Arc;

use eco_canvas::{Editor, ElementId, Kind, Scene};
use gpui::{AppContext as _, Context};

use super::cache::Cache;
use super::camera::Camera;
use super::store::Disk;
use super::{clock, paint, Board, CanvasEvent, CanvasView};

/// Everything a board needs to show its first frame, made off the UI thread.
fn read(path: &Path, camera: Option<Camera>, size: [f32; 2]) -> Result<Loaded, String> {
    let (scene, disk) = Disk::open(path)?;
    let camera = camera.unwrap_or_else(|| Camera::fit(scene.bounds(), size));
    let area = camera.visible(size);
    let visible: Vec<_> = scene
        .elements()
        .iter()
        .filter(|e| paint::visible(e, area))
        .collect();
    let mut cache = Cache::default();
    cache.prebuild(&visible, camera.bucket());
    Ok(Loaded {
        board: Board {
            editor: Editor::new(scene, clock().1),
            disk: Arc::new(disk),
            saved: 0,
            conversions: Vec::new(),
        },
        cache,
        camera,
    })
}

/// "Claude agregó 6 figuras", when the group of what was added says who it was.
fn announce(scene: &Scene, added: &[ElementId]) -> Option<String> {
    let figures: Vec<_> = added
        .iter()
        .filter_map(|id| scene.get(id))
        .filter(|e| !matches!(&e.kind, Kind::Text(t) if t.container.is_some()))
        .collect();
    let agent = figures.iter().find_map(|e| {
        let group = e.groups.iter().find_map(|g| g.rsplit_once(':'))?;
        Some(group.0.trim()).filter(|name| !name.is_empty())
    })?;
    let mut letters = agent.chars();
    let name: String = letters
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .chain(letters)
        .collect();
    let count = figures.len();
    let noun = if count == 1 { "figura" } else { "figuras" };
    Some(format!("{name} agregó {count} {noun}"))
}

struct Loaded {
    board: Board,
    cache: Cache,
    camera: Camera,
}

impl CanvasView {
    /// Reads the file; with a camera the view stays where it is. What is on screen is only
    /// replaced by something that could be read.
    pub(super) fn load(&mut self, camera: Option<Camera>, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else {
            return;
        };
        let size = self.size;
        let fit = camera.is_none();
        // A reload must not throw away what is edited while it runs.
        let revision = self.board.as_ref().map(|b| b.editor.revision());
        let conflict = self.conflict;
        let work = cx.background_spawn(async move { read(&path, camera, size) });
        self.loading = Some(cx.spawn(async move |this, cx| {
            let loaded = work.await;
            // A failed update means the window is gone.
            let _ = this.update(cx, |view, cx| {
                view.loading = None;
                let edited = view.board.as_ref().map(|b| b.editor.revision()) != revision;
                match loaded {
                    Ok(_) if (edited && !conflict) || view.held() => {}
                    // Only additions (an agent's) come in as one step, history and all.
                    Ok(loaded) if !fit && !conflict && view.merge(&loaded.board, cx) => {
                        view.check_disk(cx);
                    }
                    Ok(loaded) => {
                        view.board = Some(loaded.board);
                        view.cache = loaded.cache;
                        view.camera = if fit { loaded.camera } else { view.camera };
                        view.fit_pending = fit;
                        view.error = None;
                        view.conflict = false;
                        view.save_timer = None;
                        view.ui.over = None;
                        if let Some(board) = &view.board {
                            view.ui.prune(board.editor.scene());
                        }
                        view.want_cards(cx);
                        // It may have been written again while it was being read.
                        view.check_disk(cx);
                    }
                    Err(e) if view.board.is_some() => cx.emit(CanvasEvent::Notice(format!(
                        "No se pudo leer la versión del disco: {e}"
                    ))),
                    Err(e) => view.error = Some(e),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Takes a newer reading of the file as one undo step when all it does is add. `false`,
    /// changing nothing, when it did something else.
    fn merge(&mut self, newer: &Board, cx: &mut Context<Self>) -> bool {
        let dirty = self.is_dirty();
        let Some(board) = self.board.as_mut().filter(|_| !dirty) else {
            return false;
        };
        board.editor.set_now(clock().0);
        let Some(added) = board.editor.merge(newer.editor.scene()) else {
            return false;
        };
        board.disk = newer.disk.clone();
        board.saved = board.editor.revision();
        if let Some(said) = announce(board.editor.scene(), &added) {
            cx.emit(CanvasEvent::Notice(said));
        }
        self.want_cards(cx);
        true
    }

    /// Reads the file again, quietly and keeping the view, if someone else (an agent) wrote it and
    /// there is nothing unsaved. With unsaved changes the next write asks which to keep.
    pub fn check_disk(&mut self, cx: &mut Context<Self>) {
        if self.is_dirty() || self.saving || self.loading.is_some() || self.held() {
            return;
        }
        let Some(disk) = self.board.as_ref().map(|b| b.disk.clone()) else {
            return;
        };
        let moved = cx.background_spawn(async move { disk.moved() && disk.path.exists() });
        cx.spawn(async move |this, cx| {
            if !moved.await {
                return;
            }
            let _ = this.update(cx, |view, cx| {
                if !view.is_dirty() {
                    view.load(Some(view.camera), cx);
                }
            });
        })
        .detach();
    }
}
