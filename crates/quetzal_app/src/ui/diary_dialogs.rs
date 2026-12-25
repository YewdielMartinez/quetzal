//! The bodies of "Pasar lo pendiente a hoy" and "Resumen de versión".

use gpui::{div, prelude::*, px, ClickEvent, Context, Div, SharedString};
use mk_ui::{Checkbox, ScrollArea};

use crate::app::{day_label, CarryOver, QuetzalApp, Release};

const LIST_H: f32 = 260.0;

impl QuetzalApp {
    fn check_row(
        &self,
        id: SharedString,
        label: String,
        on: bool,
        set: impl Fn(&mut QuetzalApp, bool, &mut Context<QuetzalApp>) + 'static,
        cx: &mut Context<Self>,
    ) -> Div {
        let app = cx.weak_entity();
        let selector = id.clone();
        div()
            .debug_selector(move || selector.to_string())
            .flex_none()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                Checkbox::new(id, &self.theme)
                    .checked(on)
                    .on_change(move |on, _, cx| {
                        // A failed update means the window is gone.
                        let _ = app.update(cx, |app, cx| set(app, on, cx));
                    }),
            )
            .child(div().flex_1().min_w_0().truncate().child(label))
    }

    pub(super) fn carry_body(&self, state: &CarryOver, cx: &mut Context<Self>) -> Div {
        let c = self.theme.colors;
        let rows = state.lines.iter().zip(&state.chosen).enumerate();
        let rows: Vec<Div> = rows
            .map(|(index, (line, on))| {
                self.check_row(
                    format!("carry-line-{index}").into(),
                    line.text.clone(),
                    *on,
                    move |app, on, cx| app.choose_carry(index, on, cx),
                    cx,
                )
            })
            .collect();
        let list = ScrollArea::new("carry-lines", &self.theme)
            .max_h(px(LIST_H))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .children(rows);
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(
                div()
                    .text_color(c.muted)
                    .child(format!("Sin marcar el {}", day_label(state.day))),
            )
            .child(list)
            .child(
                div()
                    .text_size(px(self.theme.typography.ui_size_sm))
                    .text_color(c.muted)
                    .child(format!(
                        "{} de {} elegidas",
                        state.count(),
                        state.lines.len()
                    )),
            )
    }

    pub(super) fn release_body(&self, state: &Release, cx: &mut Context<Self>) -> Div {
        let c = self.theme.colors;
        // Chips, as the templates of "Nueva nota": a menu would fight the dialog for the keys.
        let chips: Vec<_> = state
            .projects
            .iter()
            .enumerate()
            .map(|(index, project)| {
                let chosen = index == state.project;
                div()
                    .id(("release-project", index))
                    .debug_selector(move || format!("release-project-{index}"))
                    .px(px(10.0))
                    .py(px(3.0))
                    .rounded(px(7.0))
                    .border_1()
                    .border_color(c.surface_4)
                    .cursor_pointer()
                    .when(chosen, |d| {
                        d.bg(c.accent)
                            .border_color(c.accent)
                            .text_color(c.on_accent)
                    })
                    .when(!chosen, |d| d.hover(move |s| s.bg(c.surface_3)))
                    .child(project.name.clone())
                    .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                        app.release_project(index, cx);
                    }))
            })
            .collect();
        let projects = ScrollArea::new("release-projects", &self.theme)
            .flex_1()
            .min_w_0()
            .max_h(px(90.0))
            .flex()
            .flex_wrap()
            .gap(px(6.0))
            .children(chips);
        let row = |label: &'static str| {
            div().flex().items_center().gap(px(8.0)).child(
                div()
                    .flex_none()
                    .w(px(64.0))
                    .text_color(c.muted)
                    .child(label),
            )
        };
        let field =
            |field: &gpui::Entity<mk_ui::TextField>| div().flex_1().min_w_0().child(field.clone());
        let problem = state.error.clone().or_else(|| state.problem(cx));
        let file = state.file(cx).map(|file| format!("Se creará {file}"));
        div()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .child(row("Proyecto").child(projects))
            .child(row("Desde").child(field(&state.from)))
            .child(row("Hasta").child(field(&state.to)))
            .child(row("Versión").child(field(&state.version)))
            .when(!state.is_personal(), |d| {
                d.child(self.check_row(
                    "release-commits".into(),
                    "Incluir los commits".into(),
                    state.commits,
                    |app, on, cx| app.release_commits(on, cx),
                    cx,
                ))
            })
            .children(file.map(|file| {
                div()
                    .text_size(px(self.theme.typography.ui_size_sm))
                    .text_color(c.muted)
                    .child(file)
            }))
            .children(problem.map(|p| {
                div()
                    .debug_selector(|| "release-problem".into())
                    .text_color(c.warning)
                    .child(p)
            }))
    }
}
