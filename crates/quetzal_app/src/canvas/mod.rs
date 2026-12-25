//! The whiteboard: an `.excalidraw` file on screen. `eco_canvas` owns the file and its editing,
//! `eco_sketch` the hand drawn paths; here they are cached, painted and saved.
//!
//! [`CanvasView`] is the entity. Every change goes through [`CanvasView::edit`] (or
//! [`CanvasView::apply`]), which saves after a pause; nothing runs while nothing changes.

pub mod actions;
pub mod arrow;
pub mod bench;
pub mod cache;
pub mod camera;
mod card_paint;
mod clipboard;
pub mod colors;
pub mod convert;
mod demo;
pub mod drag;
pub mod draw;
pub mod embed;
pub mod export;
pub mod fit;
pub mod import;
pub mod input;
pub mod insert;
pub mod interact;
pub mod keys;
pub mod link;
mod live;
mod load;
pub mod look;
pub mod map;
pub mod menu;
pub mod mesh;
pub mod os_clipboard;
pub mod overlay;
pub mod paint;
pub mod pictures;
pub mod pixels;
pub mod props;
pub mod rotated;
pub mod save;
pub mod select;
pub mod sketch;
pub mod snap;
pub mod store;
pub mod text;
mod text_edit;
pub mod tool;
pub mod view;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eco_canvas::{CanvasError, Change, Command, Editor, ElementId, StylePatch};
use gpui::{Context, EventEmitter, FocusHandle, Task, Window};
use mk_theme::Theme;
use mk_ui::{ContextMenuHandle, Hsva};
use quetzal_vault::Card;

use cache::Cache;
use camera::Camera;
use interact::{Env, Interaction};
use look::CanvasPrefs;
use store::Disk;
use tool::Tool;

use crate::app::Conversion;
use crate::settings::CanvasStroke;
use crate::tree::FileRef;

/// The view size assumed until it is first painted.
const FIRST_SIZE: [f32; 2] = [900.0, 620.0];

pub enum CanvasEvent {
    Notice(String),
    /// Limpio or A mano was chosen, to be remembered.
    Pen(CanvasStroke),
    /// The style, the grid or the guides changed.
    Prefs(CanvasPrefs),
    /// A card was found whose target is not known yet.
    Links,
    /// A link or a card is to be opened.
    Open(String),
    /// `@` or the card tool: a card is wanted, centred here.
    PickCard(eco_canvas::Point),
    /// "Convertir en tareas", for the selection.
    Convert,
    /// "Agregar enlace" for this element.
    EditLink(ElementId),
    /// "Exportar".
    Export,
    /// "Copiar como imagen".
    CopyImage,
    /// A file of the tree was dropped here.
    Dropped(FileRef, eco_canvas::Point),
    /// The step that linked these tasks was undone.
    Unconvert(Arc<Conversion>),
    /// And done again.
    Reconvert(Arc<Conversion>),
}

struct Board {
    editor: Editor,
    disk: Arc<Disk>,
    /// The revision the file holds.
    saved: u64,
    /// The undo steps that linked new tasks, and what each created. Gone with the history: when
    /// the board is closed or read from disk again.
    conversions: Vec<(u64, Arc<Conversion>)>,
}

impl Board {
    fn conversion(&self, step: Option<u64>) -> Option<Arc<Conversion>> {
        let step = step?;
        let found = self.conversions.iter().find(|c| c.0 == step)?;
        Some(found.1.clone())
    }
}

pub struct CanvasView {
    theme: Theme,
    pub focus: FocusHandle,
    /// Pause after the last change before it is written.
    pub autosave: Duration,
    path: Option<PathBuf>,
    board: Option<Board>,
    /// Why the board could not be read; it is then never written.
    error: Option<String>,
    loading: Option<Task<()>>,
    cache: Cache,
    pub(crate) pictures: pictures::Pictures,
    /// Pictures being read to be added.
    inserting: usize,
    /// Where the pictures of the clipboard come from.
    pub system: os_clipboard::SystemClipboard,
    camera: Camera,
    /// "Ver todo" once the real size is known.
    fit_pending: bool,
    /// Of the canvas element in the window.
    origin: [f32; 2],
    size: [f32; 2],
    /// Where the pointer was while dragging the view.
    pan: Option<[f32; 2]>,
    space: bool,
    save_timer: Option<Task<()>>,
    saving: bool,
    /// The revision that holds links to tasks just created and not written yet.
    linking: Option<u64>,
    /// The file changed under unsaved changes; the user picks.
    conflict: bool,
    /// Development: when the open started, until the first frame.
    opening: Option<Instant>,
    /// Development (`--canvas-bench`).
    pub bench: Option<bench::Bench>,
    /// Tools, selection and the gesture in progress.
    ui: Interaction,
    /// The look of what is drawn.
    pen: CanvasStroke,
    prefs: CanvasPrefs,
    /// The pointer over the board, in window pixels.
    pointer: Option<[f32; 2]>,
    /// The picker open beside the panel.
    pub(crate) flyout: Option<Flyout>,
    /// The colour of the open picker, which keeps the hue of greys.
    pub(crate) picker: Hsva,
    /// The left button is down, somewhere in the window.
    pub(crate) holding: bool,
    adjusting: bool,
    pub(crate) menu: ContextMenuHandle,
    /// Where the context menu was asked for.
    menu_at: Option<[f32; 2]>,
    pub(crate) panel_scroll: gpui::ScrollHandle,
    /// What the panel drew last: the test platform never forgets the bounds of what is gone.
    #[cfg(test)]
    pub(crate) drawn: std::cell::RefCell<Vec<String>>,
    /// The text being typed.
    writing: Option<text_edit::Writing>,
    /// A dialog of the app is on top: the keys are not for the board.
    modal: bool,
    /// What each card link leads to, as the app last read it.
    cards: HashMap<String, Card>,
    /// Words searched, to centre on where they are written.
    reveal: Option<String>,
    /// Development (`--canvas-demo`).
    pub demo: Option<String>,
}

impl EventEmitter<CanvasEvent> for CanvasView {}

/// Milliseconds since the Unix epoch, and a seed for ids.
fn clock() -> (u64, u64) {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    (since.as_millis() as u64, since.as_nanos() as u64)
}

impl CanvasView {
    pub fn new(theme: Theme, cx: &mut Context<Self>) -> Self {
        Self {
            theme,
            focus: cx.focus_handle(),
            autosave: Duration::from_millis(800),
            path: None,
            board: None,
            error: None,
            loading: None,
            cache: Cache::default(),
            pictures: Default::default(),
            inserting: 0,
            system: Default::default(),
            camera: Camera::default(),
            fit_pending: false,
            origin: [0.0; 2],
            size: FIRST_SIZE,
            pan: None,
            space: false,
            save_timer: None,
            saving: false,
            linking: None,
            conflict: false,
            opening: None,
            bench: None,
            ui: Interaction::default(),
            pen: CanvasStroke::default(),
            prefs: CanvasPrefs::default(),
            pointer: None,
            flyout: None,
            picker: Hsva::new(0.0, 0.0, 0.0, 1.0),
            holding: false,
            adjusting: false,
            menu: ContextMenuHandle::new(),
            menu_at: None,
            panel_scroll: gpui::ScrollHandle::new(),
            #[cfg(test)]
            drawn: Default::default(),
            writing: None,
            modal: false,
            cards: HashMap::new(),
            reveal: None,
            demo: None,
        }
    }

    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        if let Some(writing) = &self.writing {
            writing.set_theme(theme, cx);
        }
        cx.notify();
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn editor(&self) -> Option<&Editor> {
        self.board.as_ref().map(|b| &b.editor)
    }

    /// Of the board in the window.
    pub(crate) fn width(&self) -> f32 {
        self.size[0]
    }

    pub(crate) fn theme(&self) -> Theme {
        self.theme
    }

    #[allow(dead_code)] // For the panels and the tests.
    pub fn camera(&self) -> Camera {
        self.camera
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn is_loading(&self) -> bool {
        self.loading.is_some()
    }

    pub fn is_dirty(&self) -> bool {
        self.board
            .as_ref()
            .is_some_and(|b| b.editor.revision() != b.saved)
    }

    pub fn is_saving(&self) -> bool {
        self.saving
    }

    pub fn in_conflict(&self) -> bool {
        self.conflict
    }

    /// A window point in world coordinates.
    pub fn to_world(&self, at: [f32; 2]) -> eco_canvas::Point {
        self.camera
            .to_world([at[0] - self.origin[0], at[1] - self.origin[1]])
    }

    /// A world point in window coordinates.
    #[allow(dead_code)] // For what floats over the board.
    pub fn to_window(&self, at: eco_canvas::Point) -> [f32; 2] {
        let p = self.camera.to_screen(at);
        [p[0] + self.origin[0], p[1] + self.origin[1]]
    }

    pub fn tool(&self) -> Tool {
        self.ui.tool()
    }

    /// The tool stays after drawing.
    pub fn tool_locked(&self) -> bool {
        self.ui.locked()
    }

    /// The selected elements, the whole groups.
    #[allow(dead_code)] // For the properties panel.
    pub fn selection(&self) -> &[ElementId] {
        self.ui.selection()
    }

    #[allow(dead_code)] // For the properties panel and the tests.
    pub fn set_selection(&mut self, ids: Vec<ElementId>, cx: &mut Context<Self>) {
        self.settle(cx);
        self.ui.select(ids);
        cx.notify();
    }

    pub fn set_tool(&mut self, tool: Tool, locked: bool, cx: &mut Context<Self>) {
        self.settle(cx);
        self.ui.choose(tool, locked);
        cx.notify();
    }

    pub fn pen(&self) -> CanvasStroke {
        self.pen
    }

    /// What the settings remember.
    pub fn restore(&mut self, pen: CanvasStroke, prefs: CanvasPrefs) {
        self.pen = pen;
        self.prefs = prefs;
    }

    #[cfg(test)]
    pub fn prefs(&self) -> &CanvasPrefs {
        &self.prefs
    }

    /// Limpio or A mano, for what is drawn from now on and for the selection.
    pub fn set_pen(&mut self, pen: CanvasStroke, window: &mut Window, cx: &mut Context<Self>) {
        self.settle(cx);
        self.pen = pen;
        // The font follows the stroke again.
        if self.prefs.look.font_family.take().is_some() {
            cx.emit(CanvasEvent::Prefs(self.prefs.clone()));
        }
        self.restyle(
            StylePatch {
                roughness: Some(pen.roughness()),
                font_family: Some(pen.font_family()),
                ..StylePatch::default()
            },
            window,
            cx,
        );
        cx.emit(CanvasEvent::Pen(pen));
        cx.notify();
    }

    /// Changes the style of the selection, lays its texts out again, as one undo step.
    pub fn restyle(&mut self, patch: StylePatch, window: &mut Window, cx: &mut Context<Self>) {
        self.settle(cx);
        self.act(window, cx, |ui, editor, env| ui.restyle(editor, env, patch));
    }

    pub fn can_undo(&self) -> bool {
        self.editor().is_some_and(Editor::can_undo)
    }

    pub fn can_redo(&self) -> bool {
        self.editor().is_some_and(Editor::can_redo)
    }

    pub fn undo(&mut self, cx: &mut Context<Self>) {
        let step = self.edit(cx, |editor| {
            // A step still open is the one undone.
            editor.commit();
            let step = editor.undo_step();
            editor.undo().and(step)
        });
        let board = self.board.as_ref();
        if let Some(done) = board.and_then(|b| b.conversion(step.flatten())) {
            cx.emit(CanvasEvent::Unconvert(done));
        }
    }

    pub fn redo(&mut self, cx: &mut Context<Self>) {
        let step = self.edit(cx, |editor| {
            editor.commit();
            let step = editor.redo_step();
            editor.redo().and(step)
        });
        let board = self.board.as_ref();
        if let Some(done) = board.and_then(|b| b.conversion(step.flatten())) {
            cx.emit(CanvasEvent::Reconvert(done));
        }
    }

    /// The app has a dialog or a palette open.
    pub fn set_modal(&mut self, modal: bool) {
        self.modal = modal;
    }

    /// Something is half done, or being typed: the board must not be replaced now.
    fn held(&self) -> bool {
        self.ui.busy() || self.writing.is_some() || self.adjusting
    }

    /// Ends what is half done, keeping it: before saving, leaving or another command.
    pub fn settle(&mut self, cx: &mut Context<Self>) {
        self.let_go(cx);
        if self.writing.is_none() && !self.ui.busy() {
            return;
        }
        let writing = self.writing.take();
        let (zoom, pen) = (self.camera.zoom, self.pen);
        let visible = self.camera.visible(self.size);
        let look = self.prefs.look.clone();
        self.change(cx, |ui, editor| {
            if let Some(writing) = writing {
                // What was typed is already on the board.
                editor.commit();
                writing.select(ui, editor);
            }
            // Ending a gesture measures no text.
            let env = Env {
                zoom,
                pen,
                measure: &|_, _, _| 0.0,
                look: &look,
                visible,
                guides: false,
                grid: false,
            };
            ui.settle(editor, env);
        });
        // A change on disk that had to wait.
        self.check_disk(cx);
    }

    /// A gesture or a key, with the real font to measure with.
    fn act<R>(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Interaction, &mut Editor, Env) -> R,
    ) -> Option<R> {
        let theme = self.theme;
        let measure = move |line: &str, family: u32, size: f64| {
            text::width(window, &theme, line, family, size)
        };
        let (zoom, pen) = (self.camera.zoom, self.pen);
        let visible = self.camera.visible(self.size);
        let (look, guides, grid) = (self.prefs.look.clone(), self.prefs.guides, self.prefs.grid);
        self.change(cx, |ui, editor| {
            let env = Env {
                zoom,
                pen,
                measure: &measure,
                look: &look,
                visible,
                guides,
                grid,
            };
            f(ui, editor, env)
        })
    }

    /// Runs `f` and paints and saves whatever it changed.
    fn change<R>(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Interaction, &mut Editor) -> R,
    ) -> Option<R> {
        let held = self.held();
        let board = self.board.as_mut()?;
        let before = board.editor.revision();
        board.editor.set_now(clock().0);
        let result = f(&mut self.ui, &mut board.editor);
        let changed = board.editor.revision() != before;
        if changed {
            self.cache.prune(board.editor.scene());
            self.ui.prune(board.editor.scene());
        }
        if !self.ui.busy() && !self.adjusting && (changed || held) && self.is_dirty() {
            self.schedule_save(cx);
        }
        if held && !self.held() {
            // A change on disk that had to wait.
            self.check_disk(cx);
        }
        if changed && !self.ui.busy() {
            self.want_cards(cx);
        }
        cx.notify();
        Some(result)
    }

    /// Shows the board at `path`. The one on screen is written first; `false` if it cannot be,
    /// and then it stays.
    pub fn open(&mut self, path: PathBuf, cx: &mut Context<Self>) -> bool {
        if self.path.as_deref() == Some(&path) && self.board.is_some() {
            self.check_disk(cx);
            return true;
        }
        if !self.flush(cx) {
            return false;
        }
        self.close(cx);
        self.path = Some(path);
        self.opening = Some(Instant::now());
        self.load(None, cx);
        true
    }

    /// Forgets the board without writing it.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.path = None;
        self.board = None;
        self.error = None;
        self.loading = None;
        self.cache = Cache::default();
        self.pictures.clear();
        self.release_pictures(cx);
        self.cards = HashMap::new();
        self.reveal = None;
        self.save_timer = None;
        self.conflict = false;
        self.linking = None;
        self.pan = None;
        self.writing = None;
        (self.holding, self.adjusting) = (false, false);
        (self.flyout, self.menu_at) = (None, None);
        self.ui = Interaction::default();
        cx.notify();
    }

    /// The one way to change a board from outside its tools: `f` uses the editor (commands,
    /// drags, undo), and whatever it changed is painted and saved. `None` while there is no board
    /// to edit.
    pub fn edit<R>(
        &mut self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Editor) -> R,
    ) -> Option<R> {
        self.settle(cx);
        self.change(cx, |_, editor| f(editor))
    }

    /// One command, one undo step.
    #[allow(dead_code)] // For the tools.
    pub fn apply(
        &mut self,
        command: Command,
        cx: &mut Context<Self>,
    ) -> Result<Change, CanvasError> {
        self.edit(cx, |editor| editor.apply(command))
            .unwrap_or_else(|| Err(CanvasError::Invalid("la pizarra no está abierta".into())))
    }

    /// The file has a new name; the board and its history stay.
    pub fn renamed(&mut self, from: &Path, to: PathBuf, cx: &mut Context<Self>) {
        if self.path.as_deref() != Some(from) {
            return;
        }
        if let Some(board) = &mut self.board {
            board.disk = Arc::new(board.disk.renamed(to.clone()));
        }
        self.path = Some(to);
        cx.notify();
    }

    /// "Ver todo".
    pub fn fit(&mut self, cx: &mut Context<Self>) {
        let bounds = self.editor().and_then(|e| e.scene().bounds());
        self.camera = Camera::fit(bounds, self.size);
        cx.notify();
    }

    /// Zooms keeping the middle of the view where it is.
    pub fn zoom_to(&mut self, zoom: f64, cx: &mut Context<Self>) {
        let middle = [self.size[0] / 2.0, self.size[1] / 2.0];
        self.camera.set_zoom_at(middle, zoom);
        cx.notify();
    }
}

/// What is open beside the properties panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flyout {
    Stroke,
    Background,
    StartHead,
    EndHead,
}

#[cfg(test)]
mod card_tests;
#[cfg(test)]
mod convert_window_tests;
#[cfg(test)]
mod drop_window_tests;
#[cfg(test)]
mod image_tests;
#[cfg(test)]
mod route_window_tests;
#[cfg(test)]
mod tool_tests;
#[cfg(test)]
mod window_tests;
