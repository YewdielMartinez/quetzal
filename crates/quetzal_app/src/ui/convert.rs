//! The preview of "Convertir en tareas": the one of the plans, with where the tasks go and which
//! wait for which.

use gpui::{
    div, prelude::*, px, AnyElement, ClickEvent, Context, FontWeight, IntoElement, SharedString,
    Window,
};
use mk_ui::dialog::Dialog as Modal;
use mk_ui::menu::MenuItem;
use mk_ui::{Button, Checkbox, ScrollArea};

use super::caption;
use super::plans::tag;
use super::split::{create_label, preview_row};
use super::tasks::{choice, neutral};
use crate::app::{DepState, QuetzalApp, Status};

impl QuetzalApp {
    /// "Proyecto" and "Columna", each a menu.
    fn convert_places(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let convert = self.canvas.convert.as_ref()?;
        let app = cx.weak_entity();
        let projects: Vec<MenuItem> = convert
            .dests
            .iter()
            .enumerate()
            .map(|(index, dest)| {
                choice(
                    &app,
                    format!("convert-project-{index}"),
                    dest.name.clone(),
                    index == convert.dest,
                    move |app, _, cx| app.convert_to(index, cx),
                )
            })
            .collect();
        let columns: Vec<MenuItem> = convert
            .dest()
            .columns
            .iter()
            .map(|(id, title)| {
                let chosen = *id == convert.column;
                let id = id.clone();
                choice(
                    &app,
                    format!("convert-column-{id}"),
                    title.clone(),
                    chosen,
                    move |app, _, cx| app.convert_column(id.clone(), cx),
                )
            })
            .collect();
        let project = SharedString::from(convert.dest().name.clone());
        let column = convert
            .dest()
            .columns
            .iter()
            .find(|c| c.0 == convert.column)
            .map_or_else(|| convert.column.clone(), |c| c.1.clone());
        let muted = self.theme.colors.muted;
        let pick = |label: &'static str, menu: mk_ui::Menu| {
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(div().text_color(muted).child(label))
                .child(menu)
        };
        let project = self.task_menu("convert-project", project, projects, cx);
        let column = self.task_menu("convert-column", column, columns, cx);
        Some(
            div()
                .flex_none()
                .flex()
                .flex_wrap()
                .gap(px(14.0))
                .child(pick("Proyecto", project))
                .child(pick("Columna", column))
                .into_any_element(),
        )
    }

    pub(super) fn render_convert(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let places = self.convert_places(cx)?;
        let convert = self.canvas.convert.as_ref()?;
        let theme = self.theme;
        let quiet = neutral(theme);
        let c = theme.colors;
        let height = (f32::from(window.viewport_size().height) - 350.0).clamp(100.0, 440.0);
        let rows = convert.rows.iter().enumerate().map(|(index, row)| {
            let app = cx.weak_entity();
            let created = row.status == Status::Created;
            let note = match row.status {
                Status::Created => Some(("Ya es tarea", c.success)),
                Status::Similar => Some(("Ya hay una igual", c.warning)),
                Status::New if row.piece.done => Some(("Hecha en la lista", c.muted)),
                Status::New if row.keeps_link() => Some(("Conserva su enlace", c.muted)),
                Status::New => None,
            };
            preview_row(
                &theme,
                Checkbox::new(format!("convert-{index}"), &theme)
                    .checked(row.checked)
                    .disabled(created)
                    .on_change(move |checked, _, cx| {
                        // A failed update means the window is gone.
                        let _ = app.update(cx, |app, cx| app.check_convert(index, checked, cx));
                    }),
                (!created).then(|| row.field.clone()),
                &row.piece.title,
                note,
            )
        });
        let rows: Vec<_> = rows.collect();
        let states = convert.dep_states();
        let name = |index: usize| {
            let row = &convert.rows[index];
            match row.status {
                Status::Created => row.piece.title.clone(),
                _ => row.field.read(cx).text().to_string(),
            }
        };
        let deps: Vec<_> = convert
            .deps
            .iter()
            .zip(&states)
            .enumerate()
            .map(|(index, (dep, state))| {
                let app = cx.weak_entity();
                let note = match state {
                    DepState::Cycle => Some(("Forma un ciclo", c.warning)),
                    DepState::Elsewhere => Some(("Está en otro proyecto", c.muted)),
                    _ => None,
                };
                let off = matches!(state, DepState::Unchecked | DepState::Elsewhere);
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        Checkbox::new(format!("convert-dep-{index}"), &theme)
                            .checked(!dep.off && !off)
                            .disabled(off)
                            .on_change(move |on, _, cx| {
                                // A failed update means the window is gone.
                                let _ =
                                    app.update(cx, |app, cx| app.toggle_dependency(index, on, cx));
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .when(*state != DepState::On, |d| d.text_color(c.muted))
                            .child(format!("«{}» espera a «{}»", name(dep.to), name(dep.from))),
                    )
                    .children(note.map(|(text, color)| tag(&theme, text, color)))
            })
            .collect();
        let has_deps = !deps.is_empty();
        let list = ScrollArea::new("convert-items", &theme)
            .max_h(px(height))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(rows)
            .when(has_deps, |list| {
                list.child(
                    div()
                        .flex_none()
                        .pt(px(6.0))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Dependencias (según las flechas)"),
                )
                .children(deps)
            });
        let looped = states.contains(&DepState::Cycle);
        let body = div()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(div().text_color(c.muted).child(format!(
                "Marca lo que quieras convertir en tarea de «{}».",
                convert.title
            )))
            .child(places)
            .child(list)
            .when(looped, |d| {
                d.child(
                    caption(
                        &theme,
                        "Las flechas forman un ciclo: esas dependencias no se crearán. Desactiva \
                         una para crear las demás.",
                    )
                    .text_color(c.warning),
                )
            })
            .children(
                convert
                    .error
                    .clone()
                    .map(|e| caption(&theme, e).text_color(c.warning)),
            );
        let count = convert.chosen();
        let footer = div()
            .flex()
            .justify_end()
            .gap(px(8.0))
            .child(
                Button::ghost("convert-cancel", &quiet, "Cancelar").on_click(cx.listener(
                    |app, _: &ClickEvent, window, cx| {
                        app.close_convert(window, cx);
                    },
                )),
            )
            .child(
                Button::primary("convert-ok", &theme, create_label(count))
                    .disabled(count == 0 || convert.busy)
                    .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                        app.confirm_convert(window, cx);
                    })),
            );
        let app = cx.weak_entity();
        Some(
            Modal::new("convert", &theme)
                .open(true)
                .title("Convertir en tareas")
                .width(560.0)
                .footer(footer)
                .on_close(move |window, cx| {
                    let _ = app.update(cx, |app, cx| app.close_convert(window, cx));
                })
                .child(body)
                .into_any_element(),
        )
    }
}
