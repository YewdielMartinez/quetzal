//! The open task.

use gpui::{
    div, prelude::*, px, AnyElement, ClickEvent, Context, Focusable as _, FontWeight, IntoElement,
    Window,
};
use mk_icons::{Icon, Rotation};
use mk_ui::{Button, ButtonSize, IconButton, ScrollArea};

use super::chips::neutral;
use crate::app::QuetzalApp;
use crate::icons::{self, AppIcon};
use crate::tasks::model::{self, ago};
use crate::tasks::open;

const WIDTH: f32 = 780.0;

/// `[[dir/Name|alias]]` as `Name`; a URI stays.
pub(super) fn link_name(text: &str) -> String {
    let inner = text.trim().trim_start_matches("[[").trim_end_matches("]]");
    if inner.contains("://") {
        return inner.to_string();
    }
    let name = inner.split('|').next().unwrap_or(inner);
    name.rsplit('/').next().unwrap_or(name).to_string()
}

impl QuetzalApp {
    fn banner_box(&self, which: AppIcon, color: gpui::Rgba, text: String) -> gpui::Div {
        let c = self.theme.colors;
        div()
            .flex_none()
            .w_full()
            .p(px(10.0))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .rounded(px(8.0))
            .bg(c.surface_1)
            .border_1()
            .border_color(c.outline_soft)
            .child(icons::icon(which, 14.0, color))
            .child(div().flex_1().min_w(px(180.0)).child(text))
    }

    pub(super) fn section(&self, title: &'static str, action: Option<AnyElement>) -> gpui::Div {
        let c = self.theme.colors;
        div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(self.theme.typography.ui_size_xs))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c.muted)
                            .child(title),
                    )
                    .children(action),
            )
    }

    fn detail_banners(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = neutral(self.theme);
        let c = theme.colors;
        let main = self.theme;
        let Some(detail) = &self.tasks.detail else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if detail.missing {
            let banner = self
                .banner_box(
                    AppIcon::TaskBlocked,
                    c.warning,
                    "El archivo de esta tarea ya no está. Lo que escribiste sigue aquí.".into(),
                )
                .child(
                    Button::ghost("task-gone-leave", &theme, "Descartar")
                        .size(ButtonSize::Sm)
                        .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                            app.resolve_missing_task(false, window, cx);
                        })),
                )
                .child(
                    Button::secondary("task-gone-keep", &theme, "Crearla de nuevo")
                        .size(ButtonSize::Sm)
                        .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                            app.resolve_missing_task(true, window, cx);
                        })),
                );
            out.push(banner.into_any_element());
        }
        if detail.doc.in_conflict() {
            let banner = self
                .banner_box(
                    AppIcon::TaskBlocked,
                    c.warning,
                    "La descripción cambió en disco mientras la editabas".into(),
                )
                .child(
                    Button::ghost("task-mine", &theme, "Conservar la mía")
                        .size(ButtonSize::Sm)
                        .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                            app.resolve_task_conflict(true, cx);
                        })),
                )
                .child(
                    Button::secondary("task-disk", &theme, "Usar la del disco")
                        .size(ButtonSize::Sm)
                        .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                            app.resolve_task_conflict(false, cx);
                        })),
                );
            out.push(banner.into_any_element());
        }
        let task = &detail.task;
        if model::in_review(&task.status) {
            let banner = self
                .banner_box(AppIcon::Review, c.warning, "Lista para tu revisión".into())
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(220.0))
                                .child(detail.comment.clone()),
                        )
                        .child(
                            Button::secondary("task-return", &theme, "Devolver")
                                .size(ButtonSize::Sm)
                                .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                                    app.return_task(cx);
                                })),
                        )
                        .child(
                            Button::primary("task-approve", &main, "Aprobar")
                                .size(ButtonSize::Sm)
                                .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                                    app.approve_task(cx);
                                })),
                        ),
                );
            out.push(banner.into_any_element());
        }
        if task.claimed.is_some() {
            let agent = task.agent.clone().unwrap_or_else(|| "Un agente".into());
            let now = open::now();
            let since = task
                .claimed
                .as_deref()
                .and_then(model::minutes_of)
                .zip(model::minutes_of(&now))
                .map_or_else(String::new, |(then, now)| ago(now - then));
            let stale = model::is_stale(task, &now);
            let text = match model::idle_minutes(task, &now).filter(|_| stale) {
                Some(idle) => format!(
                    "{agent} la tomó {since} y parece abandonada: sin actividad {}",
                    ago(idle)
                ),
                None => format!("{agent} la está haciendo (la tomó {since})"),
            };
            let color = if stale { c.warning } else { c.info };
            let banner = self
                .banner_box(AppIcon::Claimed, color, text)
                .when(stale, |d| {
                    d.child(
                        Button::secondary("task-release", &theme, "Liberar")
                            .size(ButtonSize::Sm)
                            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                                app.release_task(cx);
                            })),
                    )
                });
            out.push(banner.into_any_element());
        }
        out
    }

    pub(super) fn render_detail(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = neutral(self.theme);
        let c = theme.colors;
        let banners = self.detail_banners(cx);
        let properties = self.detail_properties(cx);
        let subtasks = self.detail_subtasks(cx);
        let links = self.detail_links(cx);
        let log = self.detail_log(cx);
        let id = self.tasks.detail.as_ref().map(|d| d.id.clone());
        let linked = id.map_or_else(Vec::new, |id| self.task_boards(&id, cx));
        let boards: Vec<AnyElement> = linked
            .iter()
            .enumerate()
            .map(|(i, board)| self.board_row(("task-board", i), board, cx))
            .collect();
        let boards = (!boards.is_empty()).then(|| {
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(
                    div()
                        .text_size(px(theme.typography.ui_size_xs))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c.muted)
                        .child("VINCULADO DESDE"),
                )
                .children(boards)
        });
        let popup = self.render_completion(window, cx);
        let floating = self.render_floating(window, cx);
        let line = self.settings.editor.line_px();
        let Some(detail) = &self.tasks.detail else {
            return div().into_any_element();
        };
        let (editor, title) = (detail.editor.clone(), detail.title.clone());
        let (note, scroll) = (detail.note.clone(), detail.scroll.clone());
        let status = if detail.doc.dirty {
            "Sin guardar"
        } else {
            "Guardada"
        };
        let typing = title.focus_handle(cx).is_focused(window);
        editor.update(cx, |field, _| field.set_lines(4, 24));
        let header = div()
            .flex_none()
            .w_full()
            .px(px(16.0))
            .py(px(8.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                IconButton::new("task-back", &theme, Icon::ChevronRight)
                    .rotate(Rotation::Deg180)
                    .size(32.0)
                    .icon_size(12.0)
                    .tooltip("Volver (Esc)")
                    .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                        app.close_detail(window, cx);
                    })),
            )
            .child(div().flex_1().text_color(c.muted).child(status))
            .child(
                Button::secondary("task-send", &theme, "Enviar a Selachi").on_click(cx.listener(
                    |app, _: &ClickEvent, _, cx| {
                        app.send_task_to_selachi(cx);
                    },
                )),
            )
            .when_some(note, |d, note| {
                d.child(
                    IconButton::new("task-raw", &theme, Icon::Note)
                        .size(32.0)
                        .icon_size(14.0)
                        .tooltip("Abrir como nota")
                        .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                            app.open_note_tab(&note, window, cx);
                        })),
                )
            });
        // No box: a border shows only where the typing goes.
        let title = div()
            .flex_none()
            .w_full()
            .px(px(6.0))
            .rounded(px(10.0))
            .border_2()
            .border_color(if typing {
                theme.focus_ring().into()
            } else {
                gpui::transparent_black()
            })
            .hover(move |s| s.bg(c.surface_1))
            .font_weight(FontWeight::SEMIBOLD)
            .child(title);
        let description = self
            .clickable(div().id("task-editor"), cx)
            .flex_none()
            .w_full()
            .min_h(px(line * 4.0 + 16.0))
            .p(px(8.0))
            .rounded(px(8.0))
            .bg(c.surface_1)
            .children(popup)
            .children(floating)
            .child(editor);
        let body = div()
            .w(px(WIDTH))
            .max_w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .px(px(24.0))
            .pt(px(8.0))
            .pb(px(40.0))
            .children(banners)
            .child(title)
            .child(properties)
            .child(description)
            .child(subtasks)
            .children(links)
            .children(boards)
            .child(log);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .child(
                ScrollArea::new("task-detail", &theme)
                    .track_scroll(scroll)
                    .flex_1()
                    .min_h_0()
                    .child(div().w_full().flex().flex_col().items_center().child(body)),
            )
            .into_any_element()
    }
}
