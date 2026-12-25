//! "Planes": the plans of the vault and the projects, or their documents.

use std::ops::Range;

use gpui::{
    div, prelude::*, px, relative, uniform_list, AnyElement, ClickEvent, Context, FontWeight,
    IntoElement, Rgba, SharedString,
};
use mk_theme::Theme;
use mk_ui::{Button, SegmentedControl};
use quetzal_vault::PlanStatus;

use super::tasks::{choice, neutral};
use crate::app::QuetzalApp;
use crate::icons::{self, AppIcon};
use crate::plans::model::{progress_label, state_label, Row, STATES};

const ROW_H: f32 = 56.0;

pub(super) fn state_color(theme: &Theme, status: PlanStatus) -> Rgba {
    let c = theme.colors;
    match status {
        PlanStatus::Draft => c.muted,
        PlanStatus::Review => c.info,
        PlanStatus::Approved | PlanStatus::Done => c.success,
        PlanStatus::ChangesRequested => c.warning,
    }
}

/// A small label tinted with `color`.
pub(super) fn tag(theme: &Theme, text: impl Into<SharedString>, color: Rgba) -> gpui::Div {
    div()
        .flex_none()
        .h(px(20.0))
        .px(px(8.0))
        .flex()
        .items_center()
        .rounded(px(10.0))
        .whitespace_nowrap()
        .bg(Rgba { a: 0.16, ..color })
        .text_color(color)
        .text_size(px(theme.typography.ui_size_xs))
        .child(text.into())
}

pub(super) const CHANGED: &str = "Cambió desde tu revisión";

/// "3 de 5" over a thin bar.
pub(super) fn progress(theme: &Theme, done: usize, total: usize) -> gpui::Div {
    let c = theme.colors;
    let fraction = done as f32 / total.max(1) as f32;
    let color = if done == total { c.success } else { c.muted };
    div()
        .flex_none()
        .w(px(88.0))
        .flex()
        .flex_col()
        .gap(px(4.0))
        .text_size(px(theme.typography.ui_size_xs))
        .text_color(c.muted)
        .child(progress_label(done, total))
        .child(
            div()
                .w_full()
                .h(px(3.0))
                .rounded(px(2.0))
                .bg(c.surface_3)
                .child(
                    div()
                        .h_full()
                        .rounded(px(2.0))
                        .w(relative(if total == 0 { 0.0 } else { fraction }))
                        .bg(color),
                ),
        )
}

impl QuetzalApp {
    fn plan_row(&self, row: &Row, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let c = theme.colors;
        let id = row.id.clone();
        let which = if row.document {
            AppIcon::Document
        } else {
            AppIcon::Plan
        };
        div()
            .id(("plan", index))
            .w_full()
            .h(px(ROW_H))
            .py(px(2.0))
            .child(
                div()
                    .id(("plan-row", index))
                    .size_full()
                    .px(px(12.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .rounded(px(10.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(c.surface_2))
                    .child(icons::icon(which, 16.0, c.muted))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().truncate().child(row.title.clone()))
                            // Under the title, so a narrow window never loses the name.
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.0))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_size(px(theme.typography.ui_size_xs))
                                    .text_color(c.muted)
                                    .when(row.changed, |d| {
                                        d.child(
                                            div().flex_none().text_color(c.warning).child(CHANGED),
                                        )
                                    })
                                    .child(div().min_w_0().truncate().child(row.place.clone())),
                            ),
                    )
                    .children(
                        row.status
                            .map(|s| tag(&theme, state_label(s), state_color(&theme, s))),
                    )
                    .when(!row.document || row.total > 0, |d| {
                        d.child(progress(&theme, row.done, row.total))
                    })
                    .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                        app.open_note(&id, window, cx);
                    })),
            )
            .into_any_element()
    }

    fn plans_header(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let quiet = neutral(theme);
        let app = cx.weak_entity();
        let documents = self.planning.documents;
        let switch = SegmentedControl::new("plans-switch", &quiet, ["Planes", "Documentos"])
            .compact(true)
            .selected(usize::from(documents))
            .on_change(move |index, _, cx| {
                // A failed update means the window is gone.
                let _ = app.update(cx, |app, cx| app.show_documents(index == 1, cx));
            });
        let weak = cx.weak_entity();
        let current = self.planning.state;
        let states = std::iter::once(None)
            .chain(STATES.map(Some))
            .map(|state| {
                let label = state.map_or("Todos los estados", state_label);
                choice(&weak, label, label, state == current, move |app, _, cx| {
                    app.filter_plans(|p| p.state = state, cx);
                })
            })
            .collect();
        let state_text = current.map_or("Estado", state_label);
        let states = self.task_menu("plan-state", format!("{state_text}  ▾"), states, cx);
        let chosen = self.planning.project.clone();
        let projects = std::iter::once(None)
            .chain(self.planning.projects().into_iter().map(Some))
            .enumerate()
            .map(|(i, project)| {
                let label = project
                    .clone()
                    .unwrap_or_else(|| "Todos los proyectos".into());
                let checked = project == chosen;
                choice(
                    &weak,
                    format!("plan-project-{i}"),
                    label,
                    checked,
                    move |app, _, cx| {
                        let project = project.clone();
                        app.filter_plans(|p| p.project = project, cx);
                    },
                )
            })
            .collect();
        let project_text = chosen.unwrap_or_else(|| "Proyecto".into());
        let projects = self.task_menu("plan-project", format!("{project_text}  ▾"), projects, cx);
        div()
            .debug_selector(|| "plans-header".into())
            .flex_none()
            .w_full()
            .px(px(16.0))
            .py(px(8.0))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .flex_none()
                    .mr(px(4.0))
                    .text_size(px(theme.typography.ui_size_xl))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if documents { "Documentos" } else { "Planes" }),
            )
            .child(div().flex_none().child(switch))
            // The filters and the main action wrap together.
            .child(
                div()
                    .flex_1()
                    .flex()
                    .justify_end()
                    .items_center()
                    .gap(px(8.0))
                    .child(states)
                    .child(projects)
                    .when(!documents, |d| {
                        d.child(Button::primary("plan-new", &theme, "Nuevo plan").on_click(
                            cx.listener(|app, _: &ClickEvent, window, cx| {
                                app.new_plan(window, cx);
                            }),
                        ))
                    }),
            )
            .into_any_element()
    }

    fn plans_empty(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let c = theme.colors;
        let documents = self.planning.documents;
        let filtered = self.planning.state.is_some() || self.planning.project.is_some();
        let (title, hint) = match (self.planning.loaded, filtered, documents) {
            (false, ..) => ("Leyendo la bóveda…", ""),
            (_, true, false) => ("Ningún plan coincide con el filtro", ""),
            (_, true, true) => ("Ningún documento coincide con el filtro", ""),
            (_, false, false) => (
                "Aún no hay planes",
                "Escribe qué vas a hacer, paso a paso. Después puedes dividirlo en tareas.",
            ),
            (_, false, true) => (
                "Aún no hay documentos de proyectos",
                "Aquí aparecen el README, la carpeta docs y las instrucciones de tus proyectos.",
            ),
        };
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.0))
            .px(px(24.0))
            .text_color(c.muted)
            .child(icons::icon(
                if documents {
                    AppIcon::Document
                } else {
                    AppIcon::Plan
                },
                40.0,
                c.muted,
            ))
            .child(title)
            .when(!hint.is_empty(), |d| {
                d.child(
                    div()
                        .max_w(px(420.0))
                        .text_center()
                        .text_size(px(theme.typography.ui_size_sm))
                        .child(hint),
                )
            })
            .when(filtered, |d| {
                d.child(
                    Button::secondary("plans-clear", &neutral(theme), "Quitar filtros").on_click(
                        cx.listener(|app, _: &ClickEvent, _, cx| {
                            app.filter_plans(
                                |p| {
                                    p.state = None;
                                    p.project = None;
                                },
                                cx,
                            );
                        }),
                    ),
                )
            })
            .into_any_element()
    }

    pub(super) fn render_plans(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let header = self.plans_header(cx);
        let visible = self.planning.visible();
        let body = if visible.is_empty() {
            self.plans_empty(cx)
        } else {
            uniform_list(
                "plans",
                visible.len(),
                cx.processor(move |app, range: Range<usize>, _, cx| {
                    let rows = app.planning.rows.clone();
                    let visible = app.planning.visible();
                    range
                        .filter_map(|ix| {
                            let index = *visible.get(ix)?;
                            Some(app.plan_row(rows.get(index)?, ix, cx))
                        })
                        .collect()
                }),
            )
            .track_scroll(self.planning.scroll.clone())
            .flex_1()
            .min_h_0()
            .px(px(8.0))
            .pb(px(8.0))
            .into_any_element()
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .child(body)
            .into_any_element()
    }
}
