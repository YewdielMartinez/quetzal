//! The preview of "Dividir en tareas".

use gpui::{
    div, prelude::*, px, AnyElement, ClickEvent, Context, Div, Entity, IntoElement, Rgba, Window,
};
use mk_theme::Theme;
use mk_ui::dialog::Dialog as Modal;
use mk_ui::{Button, Checkbox, ScrollArea, TextField};

use super::caption;
use super::plans::tag;
use super::tasks::neutral;
use crate::app::QuetzalApp;

impl QuetzalApp {
    pub(super) fn render_split(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let split = self.planning.split.as_ref()?;
        let theme = self.theme;
        let quiet = neutral(theme);
        let c = theme.colors;
        let height = (f32::from(window.viewport_size().height) - 320.0).clamp(120.0, 380.0);
        let rows = split.items.iter().enumerate().map(|(index, item)| {
            let app = cx.weak_entity();
            let found = &item.candidate;
            let note = match (found.created, found.done, found.heading) {
                (true, ..) => Some(("Ya creada", c.success)),
                (_, true, _) => Some(("Hecha en el plan", c.muted)),
                (_, _, true) => Some(("Título", c.muted)),
                _ => None,
            };
            preview_row(
                &theme,
                Checkbox::new(format!("split-{index}"), &theme)
                    .checked(item.checked)
                    .disabled(found.created)
                    .on_change(move |checked, _, cx| {
                        // A failed update means the window is gone.
                        let _ = app.update(cx, |app, cx| app.check_split(index, checked, cx));
                    }),
                (!found.created).then(|| item.field.clone()),
                &found.title,
                note,
            )
        });
        let list = ScrollArea::new("split-items", &theme)
            .max_h(px(height))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(rows);
        let body = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(div().text_color(c.muted).child(format!(
                "Marca lo que quieras convertir en tarea de «{}». Se crearán en {}.",
                split.title, split.place.name
            )))
            .child(list)
            .children(
                split
                    .error
                    .clone()
                    .map(|e| caption(&theme, e).text_color(c.warning)),
            );
        let count = split.chosen();
        let label = create_label(count);
        let footer = div()
            .flex()
            .justify_end()
            .gap(px(8.0))
            .child(
                Button::ghost("split-cancel", &quiet, "Cancelar").on_click(cx.listener(
                    |app, _: &ClickEvent, window, cx| {
                        app.close_split(window, cx);
                    },
                )),
            )
            .child(
                Button::primary("split-ok", &theme, label)
                    .disabled(count == 0 || split.busy)
                    .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                        app.confirm_split(window, cx);
                    })),
            );
        let app = cx.weak_entity();
        Some(
            Modal::new("split", &theme)
                .open(true)
                .title("Dividir en tareas")
                .width(560.0)
                .footer(footer)
                .on_close(move |window, cx| {
                    let _ = app.update(cx, |app, cx| app.close_split(window, cx));
                })
                .child(body)
                .into_any_element(),
        )
    }
}

/// One proposed task: its box, its title (a field while it can still be created) and a note.
pub(super) fn preview_row(
    theme: &Theme,
    check: Checkbox,
    field: Option<Entity<TextField>>,
    title: &str,
    note: Option<(&'static str, Rgba)>,
) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(8.0))
        .child(check)
        .child(div().flex_1().min_w_0().map(|d| {
            match field {
                Some(field) => d.child(field),
                None => d
                    .px(px(10.0))
                    .truncate()
                    .text_color(theme.colors.muted)
                    .child(title.to_string()),
            }
        }))
        .children(note.map(|(text, color)| tag(theme, text, color)))
}

/// What "Crear" says.
pub(super) fn create_label(count: usize) -> String {
    match count {
        1 => "Crear 1 tarea".to_string(),
        n => format!("Crear {n} tareas"),
    }
}
