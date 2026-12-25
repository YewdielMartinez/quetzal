//! "Pizarras": the list of boards of the vault and the projects, and the one on screen. The board
//! itself is `canvas::CanvasView`'s; `ui/canvas` draws the rest.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AppContext as _, Context, Entity, Focusable as _, Task, UniformListScrollHandle, Window,
};
use mk_theme::Theme;

use quetzal_vault::TaskId;

use super::{BoardRef, BoardSide, Dialog, QuetzalApp};
use crate::canvas::look::CanvasPrefs;
use crate::canvas::store::{self, Row};
use crate::canvas::{CanvasEvent, CanvasView};
use crate::service;
use crate::settings::CanvasStroke;

/// The place of the boards of the vault.
pub const PERSONAL: &str = "Personal";

/// The keys of the boards, listed apart in the settings.
pub const CANVAS_SHORTCUTS: &[(&str, &[&str])] = &[
    ("Seleccionar", &["V"]),
    ("Mano (mover la vista)", &["H"]),
    ("Rectángulo, rombo, elipse", &["R", "D", "O"]),
    ("Flecha, línea, lápiz", &["A", "L", "P"]),
    ("Texto, borrador", &["T", "E"]),
    ("Insertar imagen", &["9"]),
    ("Tarjeta de nota, tarea o pizarra", &["@"]),
    ("Abrir el enlace de una figura", &["Ctrl", "Clic"]),
    ("Dejar fija la herramienta", &["Q"]),
    ("Deshacer", &["Ctrl", "Z"]),
    ("Rehacer", &["Ctrl", "Shift", "Z"]),
    ("Seleccionar todo", &["Ctrl", "A"]),
    ("Copiar, cortar, pegar", &["Ctrl", "C / X / V"]),
    ("Duplicar", &["Ctrl", "D"]),
    ("Agrupar (con la pizarra activa)", &["Ctrl", "G"]),
    ("Desagrupar", &["Ctrl", "Shift", "G"]),
    ("Bloquear o desbloquear", &["Ctrl", "Shift", "L"]),
    ("Voltear en horizontal", &["Shift", "H"]),
    ("Voltear en vertical", &["Shift", "V"]),
    ("Subir o bajar una capa", &["Ctrl", "↑ / ↓"]),
    (
        "Traer al frente o enviar al fondo",
        &["Ctrl", "Shift", "↑ / ↓"],
    ),
    ("Capas, como en Excalidraw", &["Ctrl", "[ / ]"]),
    ("Cuadrícula", &["Ctrl", "'"]),
    ("Soltar las guías al arrastrar", &["Ctrl"]),
    ("Mover 1 px, o 10 px", &["Flechas", "Shift"]),
    ("Borrar", &["Supr"]),
];

pub struct CanvasUi {
    /// The section is on screen.
    pub open: bool,
    /// A board rather than the list.
    pub editing: bool,
    pub view: Entity<CanvasView>,
    /// Where boards live, and their names.
    pub places: Arc<Vec<(String, PathBuf)>>,
    pub rows: Arc<Vec<Row>>,
    pub loaded: bool,
    load_task: Option<Task<()>>,
    /// The place filtered, which new boards go to.
    pub place: Option<String>,
    pub scroll: UniformListScrollHandle,
    /// How a board is deleted; the tests do not fill the user's recycle bin.
    pub recycle: fn(&Path) -> io::Result<()>,
    /// Where the card being picked goes.
    pub(super) card_at: eco_canvas::Point,
    /// The board, index revision and card links last read, and the read running.
    pub(super) card_key: Option<(PathBuf, u64, Vec<String>)>,
    pub(super) card_task: Option<Task<()>>,
    /// The preview of "Convertir en tareas", and its read.
    pub convert: Option<super::Convert>,
    pub(super) convert_task: Option<Task<()>>,
    /// The panel of what the board links with.
    pub side_shown: bool,
    pub side: Option<BoardSide>,
    pub(super) side_task: Option<Task<()>>,
    /// The boards that point at the open task.
    pub(super) task_key: Option<(TaskId, u64)>,
    pub(super) task_boards: Vec<BoardRef>,
    pub(super) task_load: Option<Task<()>>,
}

impl CanvasUi {
    pub fn new(
        theme: Theme,
        pen: CanvasStroke,
        prefs: CanvasPrefs,
        cx: &mut Context<QuetzalApp>,
    ) -> Self {
        let view = cx.new(|cx| {
            let mut view = CanvasView::new(theme, cx);
            view.restore(pen, prefs);
            view
        });
        cx.subscribe(&view, |app, _, event, cx| match event {
            CanvasEvent::Notice(message) => app.notify_user(message.clone(), cx),
            CanvasEvent::Pen(pen) => {
                app.settings.canvas_stroke = *pen;
                app.persist_soon(cx);
            }
            CanvasEvent::Prefs(prefs) => {
                app.settings.canvas = prefs.clone();
                app.persist_soon(cx);
            }
            other => app.on_board_event(other, cx),
        })
        .detach();
        // The header shows the state of the board.
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        Self {
            open: false,
            editing: false,
            view,
            places: Arc::default(),
            rows: Arc::default(),
            loaded: false,
            load_task: None,
            place: None,
            scroll: UniformListScrollHandle::new(),
            recycle: store::recycle,
            card_at: [0.0; 2],
            card_key: None,
            card_task: None,
            convert: None,
            convert_task: None,
            side_shown: false,
            side: None,
            side_task: None,
            task_key: None,
            task_boards: Vec::new(),
            task_load: None,
        }
    }

    /// The rows the filter leaves.
    pub fn visible(&self) -> Vec<usize> {
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, r)| self.place.as_ref().is_none_or(|p| &r.place == p))
            .map(|(i, _)| i)
            .collect()
    }
}

impl QuetzalApp {
    /// A board is what shows.
    pub fn board_shown(&self) -> bool {
        self.canvas.open
            && self.canvas.editing
            && !self.tasks.open
            && !self.graph_open
            && self.settings_view.is_none()
    }

    /// Lists the boards again, off the UI thread, only while the section is on screen.
    pub(crate) fn reload_canvases(&mut self, cx: &mut Context<Self>) {
        if !self.canvas.open {
            self.canvas.loaded = false;
            return;
        }
        let Some(service) = &self.service else {
            return;
        };
        let shared = service.shared();
        let vault = self.vault_dir.join(store::VAULT_FOLDER);
        let work = cx.background_spawn(async move {
            let mut places = vec![(PERSONAL.to_string(), vault)];
            // The lock is not held while the folders are read.
            let projects = service::read(&shared).mounted_projects();
            places.extend(projects.into_iter().map(|p| {
                let folder = eco_notes::project_notes_dir(&p.path).join(store::PROJECT_FOLDER);
                (p.name, folder)
            }));
            let rows = store::list(&places);
            (places, rows)
        });
        self.canvas.load_task = Some(cx.spawn(async move |this, cx| {
            let (places, rows) = work.await;
            // A failed update means the window is gone.
            let _ = this.update(cx, |app, cx| {
                app.canvas.places = Arc::new(places);
                app.canvas.rows = Arc::new(rows);
                app.canvas.loaded = true;
                cx.notify();
            });
        }));
    }

    /// Leaving the section: the board is written now rather than after its pause.
    pub(crate) fn leave_canvases(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.canvas.open) {
            self.canvas.view.update(cx, |view, cx| view.leave(cx));
        }
    }

    /// The list, in place of the board.
    pub fn show_canvas_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.canvas.view.update(cx, |view, cx| view.leave(cx));
        self.canvas.editing = false;
        self.reload_canvases(cx);
        self.focus_editor(window, cx);
        cx.notify();
    }

    pub fn open_canvas(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if !self.close_tasks(window, cx) {
            return;
        }
        self.save_active(cx);
        self.close_completion(cx);
        let pause = Duration::from_millis(u64::from(self.settings.editor.autosave_ms));
        let opened = self.canvas.view.update(cx, |view, cx| {
            view.autosave = pause;
            view.open(path, cx)
        });
        if !opened {
            return;
        }
        self.settings_view = None;
        self.graph_open = false;
        self.plans_open = false;
        self.graph.update(cx, |g, _| g.release());
        self.canvas.open = true;
        self.canvas.editing = true;
        self.tasks.menu = None;
        self.canvas.side = None;
        self.focus_editor(window, cx);
        self.refresh_cards(cx);
        cx.notify();
    }

    pub fn filter_canvases(&mut self, place: Option<String>, cx: &mut Context<Self>) {
        self.canvas.place = place;
        self.tasks.menu = None;
        cx.notify();
    }

    /// Where new boards go: the place filtered, else the vault.
    pub(super) fn new_board_place(&self) -> (String, PathBuf) {
        let wanted = self.canvas.place.as_deref().unwrap_or(PERSONAL);
        self.canvas
            .places
            .iter()
            .find(|(name, _)| name == wanted)
            .cloned()
            .unwrap_or_else(|| {
                (
                    PERSONAL.to_string(),
                    self.vault_dir.join(store::VAULT_FOLDER),
                )
            })
    }

    /// "Nueva pizarra": in the place filtered, else in the vault.
    pub fn ask_new_canvas(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (place, folder) = self.new_board_place();
        let (field, subscription) = self.name_field("", window, cx);
        self.dialog = Some(Dialog::NewCanvas {
            place,
            folder,
            field,
            _subscription: subscription,
        });
        cx.notify();
    }

    pub fn ask_rename_canvas(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (field, subscription) = self.name_field(&store::name_of(&path), window, cx);
        self.dialog = Some(Dialog::RenameCanvas {
            path,
            field,
            _subscription: subscription,
        });
        cx.notify();
    }

    pub fn ask_delete_canvas(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.dialog = Some(Dialog::DeleteCanvas { path });
        cx.notify();
    }

    pub(super) fn create_canvas(
        &mut self,
        folder: PathBuf,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let done = cx.background_spawn(async move { store::create(&folder, &name) });
        cx.spawn_in(window, async move |this, cx| {
            let result = done.await;
            let _ = this.update_in(cx, |app, window, cx| match result {
                Ok(path) => {
                    app.open_canvas(path, window, cx);
                    app.reload_canvases(cx);
                }
                Err(e) => app.notify_user(format!("No se pudo crear la pizarra: {e}"), cx),
            });
        })
        .detach();
    }

    /// Writes the board at `path` if it is the open one; `false` if it could not be.
    fn flush_canvas_at(&mut self, path: &Path, cx: &mut Context<Self>) -> bool {
        self.canvas
            .view
            .update(cx, |view, cx| view.path() != Some(path) || view.flush(cx))
    }

    /// Renames the file and what pointed at it, in notes and boards.
    pub(super) fn rename_canvas(&mut self, path: PathBuf, name: String, cx: &mut Context<Self>) {
        if !self.flush_canvas_at(&path, cx) {
            return;
        }
        // Links are rewritten on disk, so unsaved text must be there first.
        for index in 0..self.tabs.items().len() {
            self.save_tab(index, cx);
        }
        let Some(service) = self.service.clone() else {
            return;
        };
        let from = path.clone();
        let done = service.submit(move |vault| {
            vault.apply_changes(std::slice::from_ref(&from));
            let linking = vault.links_to_board(&from);
            let to = store::rename(&from, &name).map_err(|e| e.to_string())?;
            let followed = vault.follow_board_rename(linking, &to);
            Ok::<_, String>((to, followed))
        });
        cx.spawn(async move |this, cx| {
            let Ok(result) = done.await else {
                return;
            };
            let _ = this.update(cx, |app, cx| match result {
                Ok((to, followed)) => {
                    app.canvas
                        .view
                        .update(cx, |view, cx| view.renamed(&path, to, cx));
                    let skipped = followed.boards.as_ref().map_or(0, |b| b.skipped.len());
                    let left = followed.left + skipped;
                    if left > 0 {
                        app.notify_user(
                            format!("Renombrada; {left} archivos conservan el enlace antiguo"),
                            cx,
                        );
                    }
                    if let Some(rewrite) = followed.boards {
                        app.rewrite_boards(rewrite, cx);
                    }
                    app.reload_canvases(cx);
                    app.after_write(cx);
                }
                Err(e) => app.notify_user(format!("No se pudo renombrar: {e}"), cx),
            });
        })
        .detach();
    }

    pub(super) fn delete_canvas(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        // What goes to the bin has the last changes.
        if !self.flush_canvas_at(&path, cx) {
            return;
        }
        self.canvas.view.update(cx, |view, cx| {
            if view.path() == Some(&path) {
                view.close(cx);
            }
        });
        if self.canvas.view.read(cx).path().is_none() {
            self.canvas.editing = false;
        }
        let recycle = self.canvas.recycle;
        let done = cx.background_spawn(async move { recycle(&path) });
        cx.spawn(async move |this, cx| {
            let result = done.await;
            let _ = this.update(cx, |app, cx| {
                if let Err(e) = result {
                    app.notify_user(format!("No se pudo eliminar: {e}"), cx);
                }
                app.reload_canvases(cx);
            });
        })
        .detach();
    }

    /// The keyboard goes to the board while it shows.
    pub(super) fn focus_board(&self, window: &mut Window, cx: &gpui::App) {
        window.focus(&self.canvas.view.focus_handle(cx));
    }
}
