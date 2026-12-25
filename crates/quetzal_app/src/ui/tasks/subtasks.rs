//! The card of the description's checklist.

use gpui::{div, prelude::*, px, relative, AnyElement, ClickEvent, Context, FontWeight};
use mk_ui::{Button, ButtonSize, Checkbox};

use super::chips::neutral;
use crate::app::QuetzalApp;
use crate::tasks::Pick;

impl QuetzalApp {
    pub(super) fn detail_subtasks(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = neutral(self.theme);
        let c = theme.colors;
        let Some(detail) = &self.tasks.detail else {
            return div().into_any_element();
        };
        // From the editor, so it follows what is being typed.
        let list = eco_notes::tasks_in(detail.editor.read(cx).text());
        let adding = detail
            .picker
            .as_ref()
            .filter(|p| p.kind == Pick::Subtask)
            .map(|p| p.field.clone());
        let done = list.iter().filter(|t| t.done).count();
        let total = list.len();
        let top = list.iter().map(|t| t.indent).min().unwrap_or(0);
        let header = (total > 0).then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().font_weight(FontWeight::SEMIBOLD).child("Subtareas"))
                .child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .text_color(c.muted)
                        .child(format!("{done}/{total}")),
                )
                .child(
                    div()
                        .flex_1()
                        .h(px(4.0))
                        .rounded_full()
                        .bg(c.surface_3)
                        .child(
                            div()
                                .h_full()
                                .w(relative(done as f32 / total as f32))
                                .rounded_full()
                                .bg(c.success),
                        ),
                )
        });
        let rows: Vec<AnyElement> = list
            .iter()
            .map(|task| {
                let line = task.line;
                let app = cx.weak_entity();
                div()
                    .pl(px(if task.indent > top { 24.0 } else { 0.0 }))
                    .child(
                        Checkbox::new(format!("subtask-{line}"), &theme)
                            .label(task.text.clone())
                            .checked(task.done)
                            .on_change(move |_, _, cx| {
                                let _ = app.update(cx, |app, cx| app.toggle_subtask(line, cx));
                            }),
                    )
                    .into_any_element()
            })
            .collect();
        let foot = match adding {
            Some(field) => div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().flex_1().min_w_0().child(field))
                .child(
                    Button::secondary("subtask-confirm", &theme, "Añadir")
                        .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.add_subtask(cx))),
                )
                .child(Button::ghost("subtask-close", &theme, "Cerrar").on_click(
                    cx.listener(|app, _: &ClickEvent, window, cx| app.close_picker(window, cx)),
                )),
            None => div().flex().child(
                Button::ghost("add-subtask", &theme, "+ Agregar subtarea")
                    .size(ButtonSize::Sm)
                    .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                        app.open_picker(Pick::Subtask, window, cx);
                    })),
            ),
        };
        div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(10.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(c.outline_soft)
            .bg(c.surface_1)
            .children(header)
            .children(rows)
            .child(foot)
            .into_any_element()
    }
}
