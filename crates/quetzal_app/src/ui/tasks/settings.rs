//! The board's settings.

use eco_tasks::{CardField, ColumnWidth, Density, GroupBy, Tone};
use gpui::{
    div, prelude::*, px, AnyElement, ClickEvent, Context, FontWeight, IntoElement, SharedString,
};
use mk_icons::Icon;
use mk_ui::{Button, ButtonSize, Checkbox, Chip, IconButton, ScrollArea, SegmentedControl};

use super::chips::{neutral, tinted};
use super::{choice, group_label, tone_color};
use crate::app::QuetzalApp;
use crate::tasks::grouping;

const TONES: [(Option<Tone>, &str); 7] = [
    (None, "Color de fábrica"),
    (Some(Tone::Neutral), "Gris"),
    (Some(Tone::Accent), "Acento"),
    (Some(Tone::Info), "Azul"),
    (Some(Tone::Success), "Verde"),
    (Some(Tone::Warning), "Ámbar"),
    (Some(Tone::Error), "Rojo"),
];

const FIELDS: [(CardField, &str); 6] = [
    (CardField::Priority, "Prioridad"),
    (CardField::Due, "Fecha límite"),
    (CardField::Subtasks, "Subtareas"),
    (CardField::Tags, "Etiquetas"),
    (CardField::Agent, "Agente"),
    (CardField::Links, "Vínculos"),
];

impl QuetzalApp {
    /// A labelled choice between a few values.
    fn form_choice<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        options: &[(T, &'static str)],
        current: T,
        set: fn(&mut Self, T, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = neutral(self.theme);
        let values: Vec<T> = options.iter().map(|o| o.0).collect();
        let selected = values.iter().position(|v| *v == current).unwrap_or(0);
        let app = cx.weak_entity();
        let control = SegmentedControl::new(id, &theme, options.iter().map(|o| o.1))
            .compact(true)
            .selected(selected)
            .on_change(move |index, _, cx| {
                if let Some(value) = values.get(index).copied() {
                    let _ = app.update(cx, |app, cx| set(app, value, cx));
                }
            });
        div().flex().child(control).into_any_element()
    }

    fn column_rows(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = neutral(self.theme);
        let Some(form) = &self.tasks.form else {
            return Vec::new();
        };
        let count = form.columns.len();
        let rows: Vec<_> = form
            .columns
            .iter()
            .map(|c| {
                (
                    c.id.clone(),
                    c.field.clone(),
                    form.view.colors.get(&c.id).copied(),
                )
            })
            .collect();
        let mut board = self.tasks.board();
        board.view = form.view.clone();
        let app = cx.weak_entity();
        rows.into_iter()
            .enumerate()
            .map(|(i, (id, field, chosen))| {
                let button = |name: &str, icon, tooltip: &'static str| {
                    IconButton::new(SharedString::from(format!("{name}-{i}")), &theme, icon)
                        .size(32.0)
                        .icon_size(12.0)
                        .tooltip(tooltip)
                };
                let menu_id: SharedString = format!("col-color-{id}").into();
                let tone = grouping::status_tone(&board, &id);
                let name = TONES.iter().find(|t| t.0 == chosen);
                let label = name.map_or("Color", |t| if t.0.is_none() { "Color" } else { t.1 });
                let tint = tinted(self.theme, tone_color(&self.theme, tone));
                let toggle = menu_id.clone();
                let trigger =
                    Chip::new(menu_id.clone(), &tint, label).on_click(cx.listener(
                        move |app, _: &ClickEvent, _, cx| app.toggle_task_menu(&toggle, cx),
                    ));
                let items = TONES
                    .iter()
                    .map(|&(tone, name)| {
                        let id = id.clone();
                        choice(&app, name, name, tone == chosen, move |app, _, cx| {
                            app.set_column_tone(id.clone(), tone, cx);
                        })
                    })
                    .collect();
                let menu = self.menu_on(menu_id, trigger, items, cx);
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(div().flex_1().min_w_0().child(field))
                    .child(div().flex_none().child(menu))
                    .child(
                        button("col-up", Icon::ArrowUp, "Subir")
                            .disabled(i == 0)
                            .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                                app.move_column(i, true, cx);
                            })),
                    )
                    .child(
                        button("col-down", Icon::ArrowDown, "Bajar")
                            .disabled(i + 1 == count)
                            .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                                app.move_column(i, false, cx);
                            })),
                    )
                    .child(
                        button("col-remove", Icon::Trash, "Quitar (sus tareas van a Otras)")
                            .disabled(count == 1)
                            .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                                app.remove_column(i, cx);
                            })),
                    )
                    .into_any_element()
            })
            .collect()
    }

    /// The tags to pick as columns, in the order they were picked.
    fn tag_choices(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = neutral(self.theme);
        let Some(form) = &self.tasks.form else {
            return div().into_any_element();
        };
        let chosen = &form.view.tag_columns;
        let mut all = grouping::tag_columns(
            &self.tasks.layout.items,
            &self.tasks.scope,
            &Default::default(),
        );
        all.retain(|t| !chosen.iter().any(|c| c.eq_ignore_ascii_case(t)));
        let mut list = chosen.clone();
        list.extend(all);
        let note = if chosen.is_empty() {
            "Sin elegir ninguna se muestran todas."
        } else {
            "Las columnas siguen el orden en que las eliges."
        };
        div()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .child(div().text_color(theme.colors.muted).child(note))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.0))
                    .children(list.into_iter().map(|tag| {
                        let on = chosen.iter().any(|c| c.eq_ignore_ascii_case(&tag));
                        let app = cx.weak_entity();
                        let id = SharedString::from(format!("tag-column-{tag}"));
                        let value = tag.clone();
                        Chip::filter(id, &theme, format!("#{tag}"), on).on_toggle(
                            move |_, _, cx| {
                                let _ = app.update(cx, |app, cx| app.toggle_tag_column(&value, cx));
                            },
                        )
                    })),
            )
            .into_any_element()
    }

    pub(super) fn render_board_form(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = neutral(self.theme);
        let c = theme.colors;
        let main = self.theme;
        let columns = self.column_rows(cx);
        let tags = self.tag_choices(cx);
        let Some(form) = &self.tasks.form else {
            return div().into_any_element();
        };
        let (view, done, saving) = (form.view.clone(), form.done, form.saving);
        let (title, new_column) = (form.title.clone(), form.new_column.clone());
        let note = form.implicit().then(|| {
            div().text_color(c.muted).child(
                "Este tablero todavía no tiene archivo: usa los valores de fábrica. \
                 Al guardar se crea.",
            )
        });
        let groups: Vec<(GroupBy, &str)> =
            GroupBy::ALL.iter().map(|&g| (g, group_label(g))).collect();
        let group = self.form_choice(
            "board-group",
            &groups,
            view.group_by,
            |app, g, cx| app.edit_board_view(|v| v.group_by = g, cx),
            cx,
        );
        let finish = self.form_choice(
            "board-finish",
            &[(false, "En revisión"), (true, "Hecha")],
            done,
            |app, done, cx| app.set_board_done(done, cx),
            cx,
        );
        let density = self.form_choice(
            "board-density",
            &[
                (Density::Comfortable, "Cómodas"),
                (Density::Compact, "Compactas"),
            ],
            view.density,
            |app, d, cx| app.edit_board_view(|v| v.density = d, cx),
            cx,
        );
        let width = self.form_choice(
            "board-width",
            &[
                (ColumnWidth::Narrow, "Angosta"),
                (ColumnWidth::Normal, "Normal"),
                (ColumnWidth::Wide, "Ancha"),
            ],
            view.width,
            |app, w, cx| app.edit_board_view(|v| v.width = w, cx),
            cx,
        );
        let empty = self.form_choice(
            "board-empty",
            &[(false, "Mostrar"), (true, "Ocultar")],
            view.hide_empty,
            |app, hide, cx| app.edit_board_view(|v| v.hide_empty = hide, cx),
            cx,
        );
        let fields = div()
            .flex()
            .flex_wrap()
            .gap(px(16.0))
            .children(FIELDS.iter().map(|&(field, name)| {
                let app = cx.weak_entity();
                Checkbox::new(format!("card-{}", field.as_str()), &theme)
                    .label(name)
                    .checked(view.shows(field))
                    .on_change(move |_, _, cx| {
                        let _ = app.update(cx, |app, cx| app.toggle_card_field(field, cx));
                    })
            }));
        let label = |text: &'static str| {
            div()
                .pt(px(6.0))
                .text_size(px(theme.typography.ui_size_xs))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c.muted)
                .child(text)
        };
        let by_status = view.group_by == GroupBy::Status;
        let body = div()
            .w(px(560.0))
            .max_w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .p(px(24.0))
            .child(
                div()
                    .text_size(px(theme.typography.ui_size_xl))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Ajustes del tablero"),
            )
            .children(note)
            .child(label("Nombre"))
            .child(title)
            .child(label("Agrupar por"))
            .child(group)
            .when(view.group_by == GroupBy::Tag, |d| {
                d.child(label("Etiquetas que son columnas")).child(tags)
            })
            .child(label(if by_status {
                "Columnas"
            } else {
                "Columnas por estado"
            }))
            .children(columns)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().flex_1().min_w_0().child(new_column))
                    .child(
                        Button::secondary("col-add", &theme, "Añadir columna")
                            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.add_column(cx))),
                    ),
            )
            .child(label("En las tarjetas"))
            .child(fields)
            .child(label("Tarjetas"))
            .child(density)
            .child(label("Ancho de columna"))
            .child(width)
            .child(label("Columnas vacías"))
            .child(empty)
            .child(label("Al terminar un agente"))
            .child(finish)
            .child(
                div()
                    .pt(px(12.0))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        Button::ghost("board-reset", &theme, "Restablecer")
                            .size(ButtonSize::Md)
                            .tooltip("Vuelve a los valores de fábrica. Las tareas no cambian.")
                            .on_click(
                                cx.listener(|app, _: &ClickEvent, _, cx| app.reset_board_form(cx)),
                            ),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::ghost("board-cancel", &theme, "Cancelar").on_click(cx.listener(
                            |app, _: &ClickEvent, _, cx| {
                                app.close_board_settings(cx);
                            },
                        )),
                    )
                    .child(
                        Button::primary("board-save", &main, "Guardar")
                            .disabled(saving)
                            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                                app.save_board_settings(cx);
                            })),
                    ),
            );
        ScrollArea::new("board-form", &theme)
            .flex_1()
            .min_h_0()
            .child(div().w_full().flex().flex_col().items_center().child(body))
            .into_any_element()
    }
}
