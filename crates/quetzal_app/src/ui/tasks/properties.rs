//! The open task's properties: one row of chips. A value is a filled chip; a property without one
//! is an outlined "+" button.

use gpui::{div, prelude::*, px, AnyElement, ClickEvent, Context, IntoElement, SharedString};
use mk_ui::menu::MenuItem;
use mk_ui::{Button, Chip, Popover};

use super::chips::{neutral, status_color, tinted};
use super::choice;
use super::detail::link_name;
use crate::app::QuetzalApp;
use crate::tasks::model::{self, date_label, priority_label};
use crate::tasks::Pick;

impl QuetzalApp {
    /// A chip or "+" button that opens a menu.
    fn property(
        &self,
        id: &'static str,
        value: Option<(String, Option<gpui::Rgba>)>,
        empty: &'static str,
        items: Vec<MenuItem>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = neutral(self.theme);
        let button = SharedString::from(format!("{id}-button"));
        let toggle = cx.listener(move |app, _: &ClickEvent, _, cx| app.toggle_task_menu(id, cx));
        match value {
            Some((label, color)) => {
                let theme = color.map_or(theme, |color| tinted(self.theme, color));
                let chip = Chip::new(button, &theme, label).on_click(toggle);
                self.menu_on(id, chip, items, cx).into_any_element()
            }
            None => {
                let add = Button::outlined(button, &theme, empty).on_click(toggle);
                self.menu_on(id, add, items, cx).into_any_element()
            }
        }
    }

    fn status_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let task = &self.tasks.detail.as_ref()?.task;
        let app = cx.weak_entity();
        let board = self.tasks.board();
        let label = board
            .column_of(&task.status)
            .map_or_else(|| task.status.clone(), |col| col.title.clone());
        let items = board
            .columns
            .iter()
            .map(|col| {
                let value = col.id.clone();
                choice(
                    &app,
                    col.id.clone(),
                    col.title.clone(),
                    col.id.eq_ignore_ascii_case(&task.status),
                    move |app, _, cx| {
                        let patch = eco_tasks::TaskPatch {
                            status: Some(value.clone()),
                            ..Default::default()
                        };
                        app.patch_detail(patch, cx);
                    },
                )
            })
            .collect();
        let color = status_color(&self.theme, &board, &task.status);
        Some(self.property("detail-status", Some((label, color)), "", items, cx))
    }

    fn priority_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        use eco_tasks::Priority as P;
        let current = self.tasks.detail.as_ref()?.task.priority;
        let app = cx.weak_entity();
        let items = [
            None,
            Some(P::Urgent),
            Some(P::High),
            Some(P::Medium),
            Some(P::Low),
        ]
        .into_iter()
        .map(|p| {
            choice(
                &app,
                format!("set-{}", priority_label(p)),
                priority_label(p),
                current == p,
                move |app, _, cx| {
                    let patch = eco_tasks::TaskPatch {
                        priority: Some(p),
                        ..Default::default()
                    };
                    app.patch_detail(patch, cx);
                },
            )
        })
        .collect();
        let value = current.map(|p| {
            let color = super::priority_color(&self.theme, p).into();
            (
                format!("Prioridad {}", priority_label(current).to_lowercase()),
                Some(color),
            )
        });
        Some(self.property("detail-priority", value, "+ Prioridad", items, cx))
    }

    fn due_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let detail = self.tasks.detail.as_ref()?;
        let task = &detail.task;
        let calendar = detail.calendar.as_ref().map(|(c, _)| c.clone());
        let app = cx.weak_entity();
        let today = crate::tasks::today();
        let day = |n: i64| model::date_of(model::days(today) + n);
        let mut items: Vec<MenuItem> = [("Hoy", 0), ("Mañana", 1), ("En una semana", 7)]
            .into_iter()
            .map(|(label, n)| {
                let date = day(n);
                choice(
                    &app,
                    label,
                    label,
                    task.due == Some(date),
                    move |app, _, cx| app.set_due(Some(date), cx),
                )
            })
            .collect();
        items.push(choice(
            &app,
            "due-pick",
            "Elegir en el calendario…",
            false,
            |app, _, cx| app.open_calendar(cx),
        ));
        if task.due.is_some() {
            items.push(choice(
                &app,
                "due-none",
                "Quitar fecha",
                false,
                |app, _, cx| app.set_due(None, cx),
            ));
        }
        let value = task.due.map(|due| {
            let late = !model::is_done(&task.status) && due < today;
            let label = format!("Vence: {}", date_label(due, today));
            (label, late.then_some(self.theme.colors.error))
        });
        let menu = self.property("detail-due", value, "+ Fecha límite", items, cx);
        let theme = neutral(self.theme);
        Some(
            Popover::new("detail-calendar", &theme)
                .open(calendar.is_some())
                .width(340.0)
                .on_dismiss(move |_, cx| {
                    let _ = app.update(cx, |app, cx| app.close_calendar(cx));
                })
                .trigger(menu)
                .children(calendar)
                .into_any_element(),
        )
    }

    fn plan_menu(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let task = &self.tasks.detail.as_ref()?.task;
        let app = cx.weak_entity();
        let mut items: Vec<MenuItem> = self
            .tasks
            .data
            .plans
            .iter()
            .take(30)
            .map(|title| {
                let value = format!("[[{title}]]");
                choice(
                    &app,
                    format!("plan-{title}"),
                    title.clone(),
                    task.plan.as_ref() == Some(&value),
                    move |app, _, cx| {
                        let patch = eco_tasks::TaskPatch {
                            plan: Some(Some(value.clone())),
                            ..Default::default()
                        };
                        app.patch_detail(patch, cx);
                    },
                )
            })
            .collect();
        if items.is_empty() {
            items.push(MenuItem::label("No hay planes todavía"));
        }
        if task.plan.is_some() {
            items.push(choice(
                &app,
                "plan-none",
                "Quitar plan",
                false,
                |app, _, cx| {
                    let patch = eco_tasks::TaskPatch {
                        plan: Some(None),
                        ..Default::default()
                    };
                    app.patch_detail(patch, cx);
                },
            ));
        }
        let value = task.plan.as_deref().map(|p| (link_name(p), None));
        Some(self.property("detail-plan", value, "+ Plan", items, cx))
    }

    pub(super) fn detail_properties(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = neutral(self.theme);
        let chips = [
            self.status_menu(cx),
            self.priority_menu(cx),
            self.due_menu(cx),
            self.plan_menu(cx),
        ];
        let tags = self
            .tasks
            .detail
            .as_ref()
            .map(|d| d.task.tags.clone())
            .unwrap_or_default();
        let tags: Vec<Chip> = tags
            .into_iter()
            .map(|tag| {
                let id = SharedString::from(format!("tag-chip-{tag}"));
                let remove = tag.clone();
                Chip::new(id, &theme, format!("#{tag}")).on_remove(
                    cx.listener(move |app, _: &ClickEvent, _, cx| app.remove_tag(&remove, cx)),
                )
            })
            .collect();
        let add = Button::outlined("add-tag", &theme, "+ Etiqueta").on_click(
            cx.listener(|app, _: &ClickEvent, window, cx| app.open_picker(Pick::Tag, window, cx)),
        );
        let picker = self.picker_box(Pick::Tag, cx);
        div()
            .flex_none()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(8.0))
                    .children(chips.into_iter().flatten())
                    .children(tags)
                    .child(add),
            )
            .children(picker)
            .into_any_element()
    }
}
