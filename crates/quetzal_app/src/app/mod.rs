//! The window's state. The other files here add its behaviour; `ui` draws it.

mod assist;
mod canvas;
mod cards;
mod context;
mod convert;
mod demo;
mod eco;
mod embeds;
mod export;
mod import;
mod journal;
mod linked;
mod navigation;
mod notes;
mod ops;
mod palette;
mod panels;
mod prefs;
mod scroll_bench;
mod typing;
mod vault;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{
    actions, App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, KeyBinding,
    ScrollHandle, Subscription, Task, UniformListScrollHandle, Window, WindowAppearance,
    WindowHandle,
};
use mk_theme::{fonts, Mode, Theme};
use mk_ui::motion::set_motion_preference;
use mk_ui::selectable::SelectionGroup;
use mk_ui::toast::{ToastPlacement, Toaster};
use mk_ui::TextField;

pub use assist::Completion;
pub use canvas::{CanvasUi, CANVAS_SHORTCUTS};
pub use context::{NoteContext, Reference};
pub use convert::{Conversion, Convert, DepState, Status};
pub use demo::Demo;
pub use eco::LinkBoot;
pub use embeds::{Embed, Embeds};
pub use export::{Export, Set as SetExport};
pub use journal::{
    day_label, system_day, CalendarFrom, Capture, CarryOver, DayData, DayRow, GitError, JournalUi,
    Release,
};
pub use linked::{BoardRef, BoardSide};
pub use navigation::Nav;
pub use notes::Tab;
pub use ops::Dialog;
#[cfg(test)]
pub use palette::Command;
pub use palette::{Choice, Palette, PaletteKind};
pub use panels::{blocked, Panel, INSPECTOR_MIN_W, SIDEBAR_MIN_W};
pub(crate) use prefs::today;
pub use prefs::{Effect, Section, SettingsView};
pub use typing::{TableAction, Typing};

use crate::bridge::Bridge;
use crate::graph::{model::Mode as GraphMode, GraphEvent, GraphView};
use crate::plans::PlanUi;
use crate::queue::SaveQueue;
use crate::service::VaultService;
use crate::settings::{self, Settings, View};
use crate::tabs::Tabs;
use crate::tasks::TaskUi;
use crate::tree::{Row, Tree};

pub const KEY_CONTEXT: &str = "Quetzal";

actions!(
    quetzal,
    [
        NewNote,
        QuickSwitch,
        SearchAll,
        CloseTab,
        NextTab,
        PrevTab,
        TogglePreview,
        Save,
        ToggleSidebar,
        ToggleInspector,
        ToggleFocusMode,
        ToggleGraph,
        OpenSettings,
        CloseSettings,
        DailyNote,
        ToggleBoard,
        NewTask,
        GroupSelection,
        QuickCapture,
    ]
);

pub fn bind_keys(cx: &mut App) {
    let c = Some(KEY_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("ctrl-n", NewNote, c),
        KeyBinding::new("ctrl-p", QuickSwitch, c),
        KeyBinding::new("ctrl-k", QuickSwitch, c),
        KeyBinding::new("ctrl-shift-f", SearchAll, c),
        KeyBinding::new("ctrl-w", CloseTab, c),
        KeyBinding::new("ctrl-tab", NextTab, c),
        KeyBinding::new("ctrl-shift-tab", PrevTab, c),
        KeyBinding::new("ctrl-e", TogglePreview, c),
        KeyBinding::new("ctrl-s", Save, c),
        KeyBinding::new("ctrl-b", ToggleSidebar, c),
        KeyBinding::new("ctrl-alt-b", ToggleInspector, c),
        KeyBinding::new("ctrl-shift-e", ToggleFocusMode, c),
        KeyBinding::new("ctrl-g", ToggleGraph, c),
        // While a board has the keys, the same ones group.
        KeyBinding::new("ctrl-g", GroupSelection, Some(crate::canvas::view::CONTEXT)),
        KeyBinding::new("ctrl-,", OpenSettings, c),
        KeyBinding::new("ctrl-shift-d", DailyNote, c),
        KeyBinding::new("ctrl-shift-j", QuickCapture, c),
        KeyBinding::new("ctrl-shift-t", ToggleBoard, c),
        KeyBinding::new("ctrl-shift-n", NewTask, c),
        // Also closes the help sheet.
        KeyBinding::new("escape", CloseSettings, c),
    ]);
}

/// What the settings screen lists; keep in step with `bind_keys`.
pub const SHORTCUTS: &[(&str, &[&str])] = &[
    ("Nueva nota", &["Ctrl", "N"]),
    ("Abrir nota diaria", &["Ctrl", "Shift", "D"]),
    ("Captura rápida", &["Ctrl", "Shift", "J"]),
    ("Abrir nota o comando", &["Ctrl", "P"]),
    ("Abrir nota o comando (alternativo)", &["Ctrl", "K"]),
    ("Buscar en todas las notas", &["Ctrl", "Shift", "F"]),
    ("Guardar", &["Ctrl", "S"]),
    ("Alternar vista previa", &["Ctrl", "E"]),
    ("Cerrar pestaña", &["Ctrl", "W"]),
    ("Pestaña siguiente", &["Ctrl", "Tab"]),
    ("Pestaña anterior", &["Ctrl", "Shift", "Tab"]),
    ("Mostrar u ocultar la bóveda", &["Ctrl", "B"]),
    ("Negrita (con texto seleccionado)", &["Ctrl", "B"]),
    ("Enlace (con texto seleccionado)", &["Ctrl", "K"]),
    ("Cursiva", &["Ctrl", "I"]),
    ("Lista", &["Ctrl", "Shift", "7"]),
    ("Abrir un enlace o una nota del texto", &["Ctrl", "Clic"]),
    ("Mostrar u ocultar la información", &["Ctrl", "Alt", "B"]),
    (
        "Modo enfoque (oculta y restaura los paneles)",
        &["Ctrl", "Shift", "E"],
    ),
    ("Alternar grafo", &["Ctrl", "G"]),
    ("Abrir o cerrar el tablero", &["Ctrl", "Shift", "T"]),
    ("Nueva tarea", &["Ctrl", "Shift", "N"]),
    ("Configuración", &["Ctrl", ","]),
    ("Cerrar la configuración", &["Esc"]),
];

/// What `main` resolved before the window exists.
pub struct Boot {
    pub data_dir: PathBuf,
    pub vault_dir: PathBuf,
    pub auto_mount: bool,
    /// `--vault` was given: the agents section puts it in the commands.
    pub custom_vault: bool,
    /// `--data-dir` was given: the agents section puts it in the commands.
    pub custom_data_dir: bool,
    pub settings: Settings,
    pub warning: Option<String>,
    /// `--open-settings`.
    pub open_settings: Option<Section>,
    /// `--open-graph`.
    pub open_graph: Option<GraphMode>,
    /// `--open-completion`.
    pub open_completion: bool,
    pub link: LinkBoot,
}

pub struct QuetzalApp {
    pub theme: Theme,
    pub focus: FocusHandle,
    pub data_dir: PathBuf,
    pub vault_dir: PathBuf,
    pub auto_mount: bool,
    pub custom_vault: bool,
    pub custom_data_dir: bool,
    pub settings: Settings,
    pub notice: Option<String>,

    pub service: Option<Arc<VaultService>>,
    events_task: Option<Task<()>>,
    pub tree: Arc<Tree>,
    pub rows: Vec<Row>,
    pub collapsed: HashSet<String>,
    pub(crate) index: Arc<Vec<palette::IndexEntry>>,
    pub(crate) board_index: Arc<Vec<palette::BoardEntry>>,
    tree_task: Option<Task<()>>,
    pub tree_scroll: UniformListScrollHandle,

    pub tabs: Tabs<Tab>,
    /// The saved tabs have been reopened, so the settings may be overwritten with ours.
    restored: bool,
    pub selection: SelectionGroup,
    pub preview_scroll: ScrollHandle,
    /// The boards of the preview.
    pub embeds: Embeds,
    scroll_bench: Option<scroll_bench::ScrollBench>,

    /// The day on screen, its panel and the calendar.
    pub journal: JournalUi,
    pub context: Option<NoteContext>,
    context_task: Option<Task<()>>,

    pub palette: Option<Palette>,
    pub dialog: Option<Dialog>,
    /// Ctrl+Shift+J.
    pub capture: Option<Capture>,
    /// The autocomplete of the editor, and the token it must not reopen for.
    pub completion: Option<Completion>,
    dismissed: assist::Dismissed,
    /// Open it once the tabs are back.
    open_completion: bool,

    pub sidebar_open: bool,
    pub inspector_open: bool,
    /// The panels from before focus mode, while it is on (see `panels`).
    focus_saved: Option<(bool, bool)>,
    pub graph_open: bool,
    /// The list of plans is shown in place of the note.
    pub plans_open: bool,
    /// The boards and the one on screen.
    pub canvas: CanvasUi,
    /// Plans, documents and their review.
    pub planning: PlanUi,
    pub graph: Entity<GraphView>,
    /// How notes show in this session; starts as `settings.editor.default_view`.
    pub view: View,
    pub settings_view: Option<SettingsView>,
    /// A pending write of the settings.
    save_task: Option<Task<()>>,
    /// Scroll of the editor when it has a gutter or does not wrap, and the caret it last showed.
    pub editor_scroll: ScrollHandle,
    pub last_caret: Option<usize>,
    /// State of the writing helps: format bar, tables and the help sheet.
    pub typing: Typing,
    /// Boards, lists and the open task.
    pub tasks: TaskUi,
    pub bridge: Bridge,
    link: eco::LinkState,
    /// The note a click on the graph just opened, for the second click of a double one.
    graph_click: Option<String>,
    pub toaster: Entity<Toaster>,
    /// This window, for work that starts without one at hand.
    window: WindowHandle<QuetzalApp>,
    _subscriptions: Vec<Subscription>,
}

fn theme_for(settings: &Settings, appearance: WindowAppearance) -> Theme {
    let mode = match settings.theme.as_str() {
        "light" => Mode::Light,
        "dark" => Mode::Dark,
        "oled" => Mode::Oled,
        _ => match appearance {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Mode::Light,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Mode::Dark,
        },
    };
    Theme::from_palette_slug(&settings.palette, mode)
        .unwrap_or_else(|| Theme::for_mode(mode))
        .with_accent_str(&settings.accent)
}

impl QuetzalApp {
    pub fn new(boot: Boot, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let theme = theme_for(&boot.settings, window.appearance());
        set_motion_preference(prefs::motion_preference(boot.settings.motion));
        let focus = cx.focus_handle();
        window.focus(&focus);

        let weak = cx.weak_entity();
        let selection = SelectionGroup::new(cx);
        selection.on_link(move |url, window, cx| {
            let url = url.to_string();
            // A failed update means the window is closing.
            let _ = weak.update(cx, |app, cx| app.follow_link(&url, window, cx));
        });

        let appearance = cx.observe_window_appearance(window, |app, window, cx| {
            app.apply_theme(window, cx);
        });
        // Shortcuts need something focused; a removed field must not take them with it.
        let lost = cx.on_focus_lost(window, |app, window, _| window.focus(&app.focus));
        let quit = cx.on_app_quit(|app, cx| {
            app.flush_all(cx);
            app.persist();
            async {}
        });
        let weak = cx.weak_entity();
        // Text that cannot be written keeps the window open, with the reason on screen.
        window.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |app, cx| {
                let saved = app.flush_all(cx);
                app.persist();
                saved
            })
            // Without the app there is nothing to lose.
            .unwrap_or(true)
        });
        let activation = cx.observe_window_activation(window, |app, window, cx| {
            if window.is_window_active() {
                // The day may have changed while the window was away: drawing reads it.
                cx.notify();
                app.mount_new_projects(cx);
                app.canvas.view.update(cx, |view, cx| view.check_disk(cx));
                app.reload_canvases(cx);
            }
        });

        let (queue, queue_warning) = SaveQueue::open(&boot.data_dir);
        let graph = cx.new(|cx| GraphView::new(theme, boot.settings.graph.clone(), cx));
        let graph_events = cx.subscribe_in(&graph, window, |app, _, event, window, cx| {
            app.on_graph_event(event, window, cx);
        });
        let view = boot.settings.editor.default_view;
        let (pen, prefs) = (boot.settings.canvas_stroke, boot.settings.canvas.clone());
        let canvas = CanvasUi::new(theme, pen, prefs, cx);
        let (sidebar_open, inspector_open) =
            (boot.settings.sidebar_open, boot.settings.inspector_open);
        // Bottom right: the top holds the tabs and the editor controls.
        let toaster =
            cx.new(|cx| Toaster::new(theme, cx).with_placement(ToastPlacement::BottomRight));
        // The window being built: its root is this view.
        let handle = WindowHandle::new(window.window_handle().window_id());
        let open_settings = boot.open_settings;
        let collapsed = boot.settings.collapsed.iter().cloned().collect();
        // A link or a development flag says what to show instead.
        let asked = boot.link.uri.is_some() || open_settings.is_some() || boot.open_graph.is_some();
        let journal = JournalUi::new(boot.settings.open_today && !asked);
        let mut app = Self {
            theme,
            focus,
            data_dir: boot.data_dir,
            vault_dir: boot.vault_dir,
            auto_mount: boot.auto_mount,
            custom_vault: boot.custom_vault,
            custom_data_dir: boot.custom_data_dir,
            settings: boot.settings,
            notice: boot.warning.or(queue_warning),
            service: None,
            events_task: None,
            tree: Arc::default(),
            rows: Vec::new(),
            collapsed,
            index: Arc::default(),
            board_index: Arc::default(),
            tree_task: None,
            tree_scroll: UniformListScrollHandle::new(),
            tabs: Tabs::default(),
            restored: false,
            selection,
            preview_scroll: ScrollHandle::new(),
            embeds: Embeds::default(),
            scroll_bench: None,
            journal,
            context: None,
            context_task: None,
            palette: None,
            dialog: None,
            capture: None,
            completion: None,
            dismissed: None,
            open_completion: boot.open_completion,
            sidebar_open,
            inspector_open,
            focus_saved: None,
            graph_open: boot.open_graph.is_some(),
            plans_open: false,
            canvas,
            planning: PlanUi::default(),
            graph,
            view,
            settings_view: None,
            save_task: None,
            editor_scroll: ScrollHandle::new(),
            last_caret: None,
            typing: Typing::new(cx),
            tasks: TaskUi::new(theme, cx),
            bridge: boot.link.bridge,
            link: eco::LinkState::new(queue),
            graph_click: None,
            toaster,
            window: handle,
            _subscriptions: vec![appearance, lost, quit, graph_events, activation],
        };
        if let Some(mode) = boot.open_graph {
            app.graph.update(cx, |g, cx| g.set_mode(mode, cx));
        }
        app.start_vault(cx);
        app.install_link(boot.link.listening, boot.link.uri, window, cx);
        if let Some(section) = open_settings {
            app.open_settings(section, window, cx);
        }
        app
    }

    /// The theme of the editors: the app's, with the chosen font as monospace.
    pub(crate) fn editor_theme(&self) -> Theme {
        let mut theme = self.theme;
        theme.typography.mono_family =
            fonts::resolve(&self.settings.editor.font, fonts::MONO_FAMILY);
        theme
    }

    fn apply_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.theme = theme_for(&self.settings, window.appearance());
        let (theme, editor) = (self.theme, self.editor_theme());
        self.graph.update(cx, |g, cx| g.set_theme(theme, cx));
        self.canvas.view.update(cx, |v, cx| v.set_theme(theme, cx));
        self.toaster.update(cx, |t, cx| t.set_theme(theme, cx));
        for tab in self.tabs.items_mut() {
            tab.editor
                .update(cx, |field, cx| field.set_theme(editor, cx));
        }
        self.highlight_all(cx);
        self.retheme_tasks(cx);
        if let Some(view) = &self.settings_view {
            view.font.update(cx, |s, cx| s.set_theme(theme, cx));
            for field in [&view.folder, &view.daily, &view.journal] {
                field.update(cx, |f, cx| f.set_theme(theme, cx));
            }
        }
        cx.notify();
    }

    pub fn cycle_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings.theme = match self.theme.mode {
            Mode::Dark => "oled",
            Mode::Oled => "light",
            Mode::Light => "dark",
        }
        .into();
        self.apply_theme(window, cx);
        self.persist();
    }

    /// A dialog, the palette or a sheet holds the window.
    pub(crate) fn modal(&self) -> bool {
        self.dialog.is_some()
            || self.palette.is_some()
            || self.typing.help.is_some()
            || self.planning.split.is_some()
            || self.canvas.convert.is_some()
    }

    pub fn notify_user(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.notice = Some(message.into());
        cx.notify();
    }

    /// Writes the settings with the current tabs and tree state.
    pub fn persist(&mut self) {
        if self.restored {
            self.settings.open_tabs = self.tabs.items().iter().map(|t| t.path.clone()).collect();
            self.settings.active_tab = self.tabs.selected().map(|t| t.path.clone());
        }
        let mut collapsed: Vec<String> = self.collapsed.iter().cloned().collect();
        collapsed.sort();
        self.settings.collapsed = collapsed;
        self.store_panels();
        if let Err(e) = settings::save(&self.data_dir, &self.settings) {
            self.notice = Some(format!("No se pudieron guardar los ajustes: {e}"));
        }
    }

    /// Focus goes back to the editor, or to the window when there is none.
    pub fn focus_editor(&self, window: &mut Window, cx: &App) {
        if self.board_shown() {
            return self.focus_board(window, cx);
        }
        match self.tabs.active() {
            Some(tab)
                if self.view != View::Preview
                    && !self.tasks.open
                    && !self.graph_open
                    && !self.plans_open
                    && !self.canvas.open
                    && self.settings_view.is_none() =>
            {
                window.focus(&tab.editor.focus_handle(cx));
            }
            _ => window.focus(&self.focus),
        }
    }

    pub fn toggle_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.close_tasks(window, cx) {
            return;
        }
        self.graph_open = false;
        self.plans_open = false;
        self.leave_canvases(cx);
        self.settings_view = None;
        let view = match self.view {
            View::Preview => View::Edit,
            View::Edit | View::Split => View::Preview,
        };
        self.set_view(view, cx);
        self.focus_editor(window, cx);
    }

    pub fn toggle_graph(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.close_tasks(window, cx) {
            return;
        }
        self.graph_open = self.settings_view.take().is_some() || !self.graph_open;
        self.plans_open = false;
        self.leave_canvases(cx);
        self.graph.update(cx, |g, _| g.release());
        self.focus_editor(window, cx);
        cx.notify();
    }

    fn on_graph_event(&mut self, event: &GraphEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            GraphEvent::OpenNote(node) => {
                let Some(service) = &self.service else {
                    return;
                };
                let id = service
                    .read()
                    .notes()
                    .find(|n| n.id.as_str() == node)
                    .map(|n| n.id.clone());
                match id {
                    Some(id) => {
                        self.open_note(&id, window, cx);
                        self.graph_click = Some(node.clone());
                    }
                    None => self.notify_user("Esa nota ya no existe", cx),
                }
            }
            GraphEvent::OpenBoard(node, path) => {
                self.open_canvas(path.clone(), window, cx);
                self.graph_click = Some(node.clone());
            }
            // The same path as a link in the preview, with its bridge switches.
            GraphEvent::OpenUri(uri) => self.follow_link(&format!("app:{uri}"), window, cx),
            GraphEvent::Toggle(pref) => {
                let pref = *pref;
                self.change_settings(Effect::Save, window, cx, |s| {
                    let flag = pref.flag(&mut s.graph);
                    *flag = !*flag;
                });
            }
        }
    }

    /// A double click on a graph node: the first click already opened the note and hid the
    /// graph, so the second brings it back around that note.
    pub fn second_click(&mut self, clicks: usize, cx: &mut Context<Self>) {
        if let Some(node) = refocus(clicks, &mut self.graph_click) {
            self.graph_open = true;
            self.plans_open = false;
            self.leave_canvases(cx);
            self.settings_view = None;
            self.graph.update(cx, |g, cx| g.focus_node(node, cx));
            cx.stop_propagation();
            cx.notify();
        }
    }

    pub(crate) fn window_handle(&self) -> WindowHandle<QuetzalApp> {
        self.window
    }

    pub fn new_field(&self, placeholder: &str, cx: &mut Context<Self>) -> Entity<TextField> {
        let theme = self.theme;
        let placeholder = placeholder.to_string();
        cx.new(|cx| TextField::new(theme, cx).placeholder(placeholder))
    }
}

/// Any press consumes the remembered click; only the second of a double one uses it.
fn refocus(clicks: usize, from_graph: &mut Option<String>) -> Option<String> {
    from_graph.take().filter(|_| clicks == 2)
}

#[cfg(test)]
mod tests {
    use super::refocus;

    #[test]
    fn only_the_press_right_after_opening_from_the_graph_focuses() {
        let mut opened = Some("n".to_string());
        assert_eq!(refocus(2, &mut opened), Some("n".into()));
        assert_eq!(refocus(2, &mut opened), None);
        let mut opened = Some("n".to_string());
        assert_eq!(refocus(1, &mut opened), None);
        assert_eq!(refocus(2, &mut opened), None);
    }
}
