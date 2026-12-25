//! Layout of the window.

mod canvas;
mod capture;
mod center;
mod convert;
mod diary_dialogs;
mod editor;
mod embed;
mod export;
mod format_bar;
mod frame;
mod help;
mod inspector;
mod journal;
mod links;
mod nav;
mod overlays;
mod plans;
mod popup;
mod preview;
mod review;
mod settings;
mod sidebar;
mod split;
mod tasks;
mod titlebar;

use gpui::{div, prelude::*, px, Context, IntoElement, MouseDownEvent, Render, Window};
use mk_theme::Theme;

use crate::app::{self, PaletteKind, QuetzalApp};

pub const SIDEBAR_W: f32 = 240.0;
pub const INSPECTOR_W: f32 = 268.0;

/// The small muted caption of a panel section.
pub fn caption(theme: &Theme, text: impl Into<gpui::SharedString>) -> gpui::Div {
    div()
        .flex_none()
        .text_size(px(theme.typography.ui_size_xs))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme.colors.muted)
        .child(text.into())
}

impl QuetzalApp {
    /// The width of the content column while no inspector shows.
    pub(super) fn center_width(&self, window: &Window) -> f32 {
        let mut width = f32::from(window.viewport_size().width);
        let sidebar = self.sidebar_shown(width);
        if sidebar {
            width -= SIDEBAR_W;
        }
        if frame::chrome(&self.theme, self.settings.frame).floating() {
            width -= frame::GUTTER * if sidebar { 1.0 } else { 2.0 };
        }
        width
    }

    /// Narrow windows keep the note readable (the rules are in `app::panels`).
    pub(super) fn sidebar_shown(&self, width: f32) -> bool {
        self.sidebar_open && width >= crate::app::SIDEBAR_MIN_W
    }

    pub(super) fn inspector_shown(&self, width: f32) -> bool {
        self.inspector_open
            && !self.graph_open
            && !self.tasks.open
            && !self.plans_open
            && !self.canvas.open
            && width >= crate::app::INSPECTOR_MIN_W
    }
}

impl Render for QuetzalApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let c = theme.colors;
        let width = f32::from(window.viewport_size().width);
        // Under a dialog or a palette the board takes no keys.
        let modal = self.modal() || self.capture.is_some();
        self.canvas.view.update(cx, |view, _| view.set_modal(modal));
        let day_panel = self.inspector_shown(width) || self.journal.blank.is_some();
        self.sync_journal(day_panel, cx);
        let settings = self.settings_view.is_some();
        let chrome = frame::chrome(&theme, self.settings.frame);
        let sidebar_shown = !settings && self.sidebar_shown(width);
        let body = if settings {
            vec![self.render_settings(window, cx)]
        } else {
            let sidebar = self.sidebar_shown(width).then(|| self.render_sidebar(cx));
            let inspector = self
                .inspector_shown(width)
                .then(|| self.render_inspector(cx));
            let center = self.render_center(window, cx);
            sidebar
                .into_iter()
                .chain([center])
                .chain(inspector)
                .collect()
        };
        // The note column shows the notice itself.
        let notice = settings.then(|| self.render_notice(cx)).flatten();

        div()
            .key_context(app::KEY_CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(|app, _: &app::NewNote, window, cx| {
                app.ask_new_note(None, window, cx);
            }))
            .on_action(cx.listener(|app, _: &app::QuickSwitch, window, cx| {
                app.open_palette(PaletteKind::Switcher, window, cx);
            }))
            .on_action(cx.listener(|app, _: &app::SearchAll, window, cx| {
                app.open_palette(PaletteKind::Search, window, cx);
            }))
            .on_action(cx.listener(|app, _: &app::CloseTab, window, cx| {
                if app.settings_view.is_some() {
                    app.close_settings(window, cx);
                } else if app.tasks.open {
                    app.close_tasks(window, cx);
                } else if app.board_shown() {
                    app.show_canvas_list(window, cx);
                } else if app.plans_open || app.canvas.open {
                    app.go_to(app::Nav::Notes, window, cx);
                } else if let Some(index) = app.tabs.active_index() {
                    app.close_tab(index, window, cx);
                } else if app.journal.blank.is_some() {
                    app.leave_blank_day(window, cx);
                }
            }))
            .on_action(cx.listener(|app, _: &app::NextTab, window, cx| {
                app.cycle_tab(false, window, cx);
            }))
            .on_action(cx.listener(|app, _: &app::PrevTab, window, cx| {
                app.cycle_tab(true, window, cx);
            }))
            .on_action(cx.listener(|app, _: &app::TogglePreview, window, cx| {
                app.toggle_preview(window, cx);
            }))
            .on_action(cx.listener(|app, _: &app::Save, _, cx| {
                if app.tasks.open {
                    app.save_detail(cx);
                } else if app.board_shown() {
                    app.canvas.view.update(cx, |view, cx| view.save_now(cx));
                } else {
                    app.save_active(cx);
                }
            }))
            .on_action(cx.listener(|app, _: &app::ToggleBoard, window, cx| {
                app.toggle_board(window, cx);
            }))
            .on_action(cx.listener(|app, _: &app::NewTask, window, cx| {
                app.new_task(window, cx);
            }))
            .on_action(cx.listener(|app, _: &app::ToggleSidebar, window, cx| {
                app.toggle_panel(app::Panel::Sidebar, window, cx);
            }))
            .on_action(cx.listener(|app, _: &app::ToggleInspector, window, cx| {
                app.toggle_panel(app::Panel::Inspector, window, cx);
            }))
            .on_action(cx.listener(|app, _: &app::ToggleFocusMode, _, cx| {
                app.toggle_focus_mode(cx);
            }))
            .on_action(cx.listener(|app, _: &app::ToggleGraph, window, cx| {
                app.toggle_graph(window, cx);
            }))
            .on_action(cx.listener(|app, _: &app::OpenSettings, window, cx| {
                app.open_settings(app::Section::default(), window, cx);
            }))
            .on_action(cx.listener(|app, _: &app::QuickCapture, window, cx| {
                app.open_capture(window, cx);
            }))
            .on_action(cx.listener(|app, _: &app::CloseSettings, window, cx| {
                if app.capture.is_some() {
                    return app.close_capture(window, cx);
                }
                if app.close_help(window, cx)
                    || app.close_split(window, cx)
                    || app.close_convert(window, cx)
                {
                    return;
                }
                if app.settings_view.is_some() {
                    app.close_settings(window, cx);
                } else if !(app.tasks.open && app.escape_tasks(window, cx)) {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|app, _: &app::DailyNote, window, cx| {
                app.open_daily_note(window, cx);
            }))
            .capture_any_mouse_down(cx.listener(|app, event: &MouseDownEvent, _, cx| {
                app.second_click(event.click_count, cx);
            }))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(chrome.frame)
            .text_color(c.text)
            .font_family(theme.typography.ui_family)
            .text_size(px(theme.typography.ui_size_md))
            .child(self.render_titlebar(window, cx))
            .children(notice)
            .child(self.toaster.clone())
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .flex_row()
                    // The settings screen frames itself.
                    .when(chrome.floating() && !settings, |d| {
                        d.pr(px(frame::GUTTER))
                            .pb(px(frame::GUTTER))
                            .when(!sidebar_shown, |d| d.pl(px(frame::GUTTER)))
                    })
                    .children(body),
            )
            .children(self.render_palette(cx))
            .children(self.render_dialog(window, cx))
            .children(self.render_split(window, cx))
            .children(self.render_convert(window, cx))
            .children(self.render_help(window, cx))
            .children(self.render_capture(cx))
    }
}
