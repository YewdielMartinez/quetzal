//! The middle column: tabs, the note (editor or preview), its banners and the graph.

use gpui::{div, prelude::*, px, AnyElement, ClickEvent, Context, IntoElement, Window};
use mk_icons::{icon, Icon};
use mk_ui::{Button, IconButton, ScrollArea, SegmentedControl};

use super::{caption, frame, INSPECTOR_W, SIDEBAR_W};
use crate::app::QuetzalApp;
use crate::icons::{self, AppIcon};
use crate::settings::{Density, View};

const HEADER_H: f32 = 40.0;
const BANNER_H: f32 = 40.0;
const REVIEW_H: f32 = 48.0;
/// Title bar, note header and padding around the editor; the tab strip is added.
const CHROME_H: f32 = 34.0 + HEADER_H + 40.0;

impl QuetzalApp {
    pub(super) fn render_center(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let chrome = frame::chrome(&self.theme, self.settings.frame);
        let body = if self.tasks.open {
            self.render_tasks(window, cx)
        } else if self.graph_open {
            self.render_graph(cx)
        } else if self.canvas.open {
            self.render_canvases(cx)
        } else if self.plans_open {
            self.render_plans(cx)
        } else if self.tabs.active().is_some() {
            self.render_note(window, cx)
        } else if let Some(day) = self.journal.blank {
            self.render_blank_day(day, window, cx)
        } else {
            self.render_empty(cx)
        };
        let tabs = (!self.tabs.items().is_empty()).then(|| self.render_tabs(cx));
        chrome
            .panel_box()
            .flex_1()
            .min_w_0()
            .children(tabs)
            .children(self.render_notice(cx))
            .child(body)
            .into_any_element()
    }

    fn render_tabs(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let c = theme.colors;
        let active = self
            .tabs
            .active_index()
            .filter(|_| self.shown_note().is_some());
        let (strip_h, tab_h) = self.tab_sizes();
        let mut strip = div()
            .id("tabs")
            .flex_none()
            .h(px(strip_h))
            .w_full()
            .flex()
            .items_center()
            .gap(px(4.0))
            .px(px(8.0))
            .overflow_x_scroll();
        for (index, tab) in self.tabs.items().iter().enumerate() {
            let selected = active == Some(index);
            strip = strip.child(
                div()
                    .id(("tab", index))
                    .flex_none()
                    .max_w(px(200.0))
                    .h(px(tab_h))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .pl(px(10.0))
                    .pr(px(4.0))
                    .rounded(px(8.0))
                    .cursor_pointer()
                    .when(selected, |d| d.bg(c.surface_3))
                    .when(!selected, |d| {
                        d.text_color(c.muted).hover(move |s| s.bg(c.surface_2))
                    })
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(tab.title.clone()),
                    )
                    .when(tab.doc.dirty, |d| {
                        d.child(div().flex_none().size(px(6.0)).rounded_full().bg(c.accent))
                    })
                    .child(
                        div()
                            .id(("tab-close", index))
                            .flex_none()
                            .size(px(18.0))
                            .rounded(px(5.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .hover(move |s| s.bg(c.surface_4))
                            .child(icon(Icon::Close, 9.0, c.muted))
                            .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                app.close_tab(index, window, cx);
                            })),
                    )
                    .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                        app.activate_tab(index, window, cx);
                    })),
            );
        }
        strip.into_any_element()
    }

    /// Heights of the tab strip and of a tab.
    fn tab_sizes(&self) -> (f32, f32) {
        match self.settings.density {
            Density::Compact => (30.0, 24.0),
            Density::Normal => (36.0, 28.0),
        }
    }

    /// "Convertir en tarea", while the caret is on a loose checkbox line.
    fn convert_button(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let field = self.writable_editor()?;
        let field = field.read(cx);
        crate::tasks::convert::checkbox_line(field.text(), field.caret())?;
        Some(
            Button::secondary("note-convert", &self.theme, "Convertir en tarea")
                .size(mk_ui::ButtonSize::Sm)
                .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.convert_to_task(cx)))
                .into_any_element(),
        )
    }

    pub(super) fn render_notice(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = self.theme;
        let notice = self.notice.clone()?;
        let close = IconButton::new("notice-close", &theme, Icon::Close)
            .size(24.0)
            .icon_size(10.0)
            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                app.notice = None;
                cx.notify();
            }));
        Some(self.banner(notice, vec![close.into_any_element()]))
    }

    pub(super) fn banner(&self, text: String, actions: Vec<AnyElement>) -> AnyElement {
        let c = self.theme.colors;
        div()
            .flex_none()
            .min_h(px(BANNER_H))
            .mx(px(12.0))
            .mt(px(8.0))
            .px(px(12.0))
            .py(px(4.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .rounded(px(8.0))
            .bg(c.surface_3)
            .child(icon(Icon::Alert, 14.0, c.warning))
            .child(div().flex_1().min_w_0().child(text))
            .children(actions)
            .into_any_element()
    }

    fn render_note(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let c = theme.colors;
        let view = self.view;
        let Some(tab) = self.tabs.active() else {
            return div().into_any_element();
        };
        let (title, rel_path, read_only) = (tab.title.clone(), tab.rel_path.clone(), tab.read_only);
        let (dirty, missing, conflict) = (tab.doc.dirty, tab.missing, tab.doc.in_conflict());
        let status = if read_only {
            "Solo lectura"
        } else if dirty {
            "Sin guardar"
        } else {
            "Guardada"
        };
        let app = cx.weak_entity();
        let mode = SegmentedControl::new("note-mode", &theme, ["Editar", "Vista", "Dividida"])
            .compact(true)
            .selected(match view {
                View::Edit => 0,
                View::Preview => 1,
                View::Split => 2,
            })
            .on_change(move |index, window, cx| {
                let _ = app.update(cx, |app, cx| {
                    let view = [View::Edit, View::Preview, View::Split][index.min(2)];
                    app.set_view(view, cx);
                    app.focus_editor(window, cx);
                });
            });
        let header = div()
            .flex_none()
            .h(px(HEADER_H))
            .px(px(20.0))
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(caption(&theme, rel_path).flex_1().min_w_0().truncate()),
            )
            .children(self.journal_nav(cx))
            .children(self.convert_button(cx))
            .when(read_only, |d| d.child(icon(Icon::Lock, 12.0, c.muted)))
            .child(caption(&theme, status))
            .child(mode)
            .child(
                IconButton::new("note-help", &theme, Icon::Help)
                    .size(28.0)
                    .icon_size(14.0)
                    .tooltip("Cómo dar formato")
                    .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                        app.open_help(window, cx);
                    })),
            );

        let mut banners = Vec::new();
        if conflict {
            let mine = Button::ghost("conflict-mine", &theme, "Conservar la mía")
                .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.resolve_conflict(true, cx)));
            let disk = Button::secondary("conflict-disk", &theme, "Usar la del disco").on_click(
                cx.listener(|app, _: &ClickEvent, _, cx| app.resolve_conflict(false, cx)),
            );
            banners.push(self.banner(
                "La nota cambió en disco mientras la editabas".into(),
                vec![mine.into_any_element(), disk.into_any_element()],
            ));
        }
        if missing {
            let discard = Button::ghost("missing-drop", &theme, "Descartar").on_click(cx.listener(
                |app, _: &ClickEvent, window, cx| {
                    app.resolve_missing(false, window, cx);
                },
            ));
            let keep = Button::secondary("missing-keep", &theme, "Guardar de nuevo").on_click(
                cx.listener(|app, _: &ClickEvent, window, cx| {
                    app.resolve_missing(true, window, cx);
                }),
            );
            banners.push(self.banner(
                "El archivo se eliminó y hay cambios sin guardar".into(),
                vec![discard.into_any_element(), keep.into_any_element()],
            ));
        }

        let viewport = window.viewport_size();
        let width = f32::from(viewport.width);
        let used = CHROME_H
            + self.tab_sizes().0
            + BANNER_H * (banners.len() + usize::from(self.notice.is_some())) as f32;
        let bar_h = if self.open_review().is_some() {
            REVIEW_H
        } else {
            0.0
        };
        let free = f32::from(viewport.height) - used - bar_h - frame::GUTTER;
        let mut column = width;
        if self.sidebar_shown(width) {
            column -= SIDEBAR_W;
        }
        if self.inspector_shown(width) {
            column -= INSPECTOR_W;
        }
        if frame::chrome(&theme, self.settings.frame).floating() {
            // The margins of the panels.
            column -= frame::GUTTER * 2.0;
        }
        if view == View::Split {
            column /= 2.0;
        }
        let editor = (view != View::Preview).then(|| self.render_editor(column, free, window, cx));
        if view != View::Edit {
            self.sync_embeds(cx);
            self.scroll_bench_step(window, cx);
        }
        let preview = (view != View::Edit).then(|| {
            ScrollArea::new("preview", &theme)
                .track_scroll(self.preview_scroll.clone())
                .flex_1()
                .min_w_0()
                .min_h_0()
                .child(self.render_preview(&title, cx))
                .into_any_element()
        });
        let panel = self.inspector_shown(width);
        let bar = self.review_bar(panel, cx);
        let sheet = (bar.is_some() && !panel && self.planning.sheet).then(|| self.review_sheet(cx));
        let content = match sheet {
            Some(sheet) => sheet,
            None => div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .children(editor)
                .children(preview)
                .into_any_element(),
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .children(bar)
            .children(banners)
            .child(content)
            .into_any_element()
    }

    fn render_empty(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let c = theme.colors;
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.0))
            .child(icons::icon(AppIcon::Vault, 48.0, c.muted))
            .child(
                div()
                    .text_size(px(theme.typography.ui_size_xl))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Ninguna nota abierta"),
            )
            .child(
                div()
                    .text_color(c.muted)
                    .child("Elige una en el árbol, pulsa Ctrl+P o crea una nueva."),
            )
            .child(
                Button::secondary("empty-new", &theme, "Nueva nota").on_click(cx.listener(
                    |app, _: &ClickEvent, window, cx| app.ask_new_note(None, window, cx),
                )),
            )
            .into_any_element()
    }

    fn render_graph(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let prefs = self.settings.graph.clone();
        let highlight = self.settings.ecosystem.highlight_memory;
        let current = self.tabs.active().map(|t| t.id.to_string());
        self.graph
            .update(cx, |g, cx| g.sync(&prefs, highlight, current, cx));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.graph.clone())
            .into_any_element()
    }
}
