//! The header of the board and the lists: the title and what is shown on the left, filters and
//! the main action on the right, all on one centre line.

use eco_tasks::GroupBy;
use gpui::{
    div, prelude::*, px, AnyElement, ClickEvent, Context, Div, FontWeight, IntoElement, Stateful,
};
use mk_icons::Icon;
use mk_theme::Theme;
use mk_ui::menu::MenuItem;
use mk_ui::{Button, ButtonSize, IconButton};

use super::chips::neutral;
use super::header_layout::{header_layout, scope_label};
use super::{choice, group_label};
use crate::app::QuetzalApp;
use crate::icons::{self, AppIcon};
use crate::tasks::model::{priority_label, PERSONAL};
use crate::tasks::TaskView;

/// A square button with one of Quetzal's own icons and, when there is one, a count.
fn icon_trigger(
    theme: &Theme,
    id: &'static str,
    which: AppIcon,
    count: usize,
    tooltip: &'static str,
) -> Stateful<Div> {
    let c = theme.colors;
    div()
        .id(id)
        .flex_none()
        .h(px(CONTROL_H))
        .min_w(px(CONTROL_H))
        .px(px(if count > 0 { 10.0 } else { 0.0 }))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(5.0))
        .rounded(px(CONTROL_H / 2.0))
        .cursor_pointer()
        .bg(c.surface_3)
        .hover(move |s| s.bg(c.surface_4))
        .tooltip(mk_ui::Tooltip::text(theme, tooltip))
        .child(icons::icon(which, 14.0, c.text))
        .when(count > 0, |d| d.child(count.to_string()))
}

/// The height of every control of the header.
const CONTROL_H: f32 = 32.0;

fn group() -> Div {
    div().flex().items_center().gap(px(8.0)).min_w_0()
}

impl QuetzalApp {
    fn view_switch(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = neutral(self.theme);
        let view = self.settings.tasks.view;
        let labels = ["Tablero", "Lista", "Mis tareas"];
        let ids = ["view-board", "view-list", "view-mine"];
        div()
            .flex_none()
            .h(px(CONTROL_H))
            .p(px(2.0))
            .flex()
            .items_center()
            .gap(px(2.0))
            .rounded(px(14.0))
            .border_1()
            .border_color(theme.colors.outline_soft)
            .children(TaskView::ALL.into_iter().zip(labels).zip(ids).map(
                |((target, label), id)| {
                    let button = if target == view {
                        Button::secondary(id, &theme, label)
                    } else {
                        Button::ghost(id, &theme, label)
                    };
                    button.size(ButtonSize::Sm).on_click(
                        cx.listener(move |app, _: &ClickEvent, _, cx| {
                            app.set_task_view(target, cx)
                        }),
                    )
                },
            ))
            .into_any_element()
    }

    fn scope_menu(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let app = cx.weak_entity();
        let current = self.tasks.data.scope(&self.tasks.scope);
        let label = current.map_or_else(|| "Personal".into(), |s| scope_label(&s.name));
        let items = self
            .tasks
            .data
            .scopes
            .iter()
            .map(|s| {
                let key = s.key.clone();
                let name = if s.key == PERSONAL {
                    "Personal".to_string()
                } else {
                    s.name.clone()
                };
                choice(
                    &app,
                    s.key.clone(),
                    name,
                    s.key == self.tasks.scope,
                    move |app, _, cx| app.show_scope(key.clone(), cx),
                )
            })
            .collect();
        self.task_menu("task-scope", format!("{label}  ▾"), items, cx)
            .into_any_element()
    }

    /// Tag and priority in one menu, with how many are on.
    fn filter_menu(&mut self, icon_only: bool, cx: &mut Context<Self>) -> AnyElement {
        let app = cx.weak_entity();
        let filter = &self.tasks.filter;
        let active = usize::from(filter.tag.is_some()) + usize::from(filter.priority.is_some());
        let dirty = !filter.is_empty();
        let mut tags: Vec<String> = self
            .tasks
            .layout
            .items
            .iter()
            .flat_map(|i| i.task.tags.iter().cloned())
            .collect();
        tags.sort_by_key(|t| t.to_lowercase());
        tags.dedup_by_key(|t| t.to_lowercase());
        let mut items = vec![MenuItem::label("Etiqueta")];
        items.push(choice(
            &app,
            "tag-all",
            "Todas las etiquetas",
            filter.tag.is_none(),
            |app, _, cx| app.set_filter(|f| f.tag = None, cx),
        ));
        items.extend(tags.into_iter().take(30).map(|tag| {
            let chosen = filter.tag.as_ref() == Some(&tag);
            let value = tag.clone();
            choice(
                &app,
                format!("tag-{tag}"),
                tag,
                chosen,
                move |app, _, cx| {
                    let value = value.clone();
                    app.set_filter(|f| f.tag = Some(value), cx);
                },
            )
        }));
        use eco_tasks::Priority as P;
        items.push(MenuItem::label("Prioridad"));
        let priorities = [
            None,
            Some(P::Urgent),
            Some(P::High),
            Some(P::Medium),
            Some(P::Low),
        ]
        .into_iter()
        .map(|p| {
            let label = if p.is_none() {
                "Cualquier prioridad"
            } else {
                priority_label(p)
            };
            choice(
                &app,
                format!("priority-{label}"),
                label,
                filter.priority == p,
                move |app, _, cx| app.set_filter(|f| f.priority = p, cx),
            )
        });
        items.extend(priorities);
        if dirty {
            items.push(MenuItem::label("Filtro"));
            items.push(choice(
                &app,
                "filter-clear",
                "Quitar filtro",
                false,
                |app, _, cx| app.clear_filter(cx),
            ));
        }
        if icon_only {
            let trigger = icon_trigger(
                &neutral(self.theme),
                "task-filters-button",
                AppIcon::Filter,
                active,
                "Filtros",
            )
            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                app.toggle_task_menu("task-filters", cx);
            }));
            return self
                .menu_on("task-filters", trigger, items, cx)
                .into_any_element();
        }
        let label = match active {
            0 => "Filtros  ▾".to_string(),
            n => format!("Filtros · {n}  ▾"),
        };
        self.task_menu("task-filters", label, items, cx)
            .into_any_element()
    }

    fn group_menu(&mut self, icon_only: bool, cx: &mut Context<Self>) -> AnyElement {
        let app = cx.weak_entity();
        let current = self.tasks.board().view.group_by;
        let items = GroupBy::ALL
            .iter()
            .map(|&group| {
                let label = group_label(group);
                choice(&app, label, label, group == current, move |app, _, cx| {
                    app.set_group_by(group, cx);
                })
            })
            .collect();
        if icon_only {
            let trigger = IconButton::new("task-group-button", &neutral(self.theme), Icon::Layers)
                .size(CONTROL_H)
                .icon_size(14.0)
                .tooltip(format!("Agrupar: {}", group_label(current).to_lowercase()))
                .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                    app.toggle_task_menu("task-group", cx);
                }));
            return self
                .menu_on("task-group", trigger, items, cx)
                .into_any_element();
        }
        let label = format!("Agrupar: {}  ▾", group_label(current).to_lowercase());
        self.task_menu("task-group", label, items, cx)
            .into_any_element()
    }

    /// `width` is what the content column has for the header.
    pub(super) fn task_header(&mut self, width: f32, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let quiet = neutral(theme);
        let view = self.settings.tasks.view;
        let scope_chars = self
            .tasks
            .data
            .scope(&self.tasks.scope)
            .filter(|_| view != TaskView::Mine)
            .map_or(8, |s| s.name.chars().count());
        let fit = header_layout(width, scope_chars);
        let switch = self.view_switch(cx);
        let scopes = (view != TaskView::Mine).then(|| self.scope_menu(cx));
        let filters = self.filter_menu(fit.filters_icon, cx);
        let grouping = (view != TaskView::Mine).then(|| self.group_menu(fit.group_icon, cx));
        let settings = (view == TaskView::Board).then(|| {
            IconButton::new("board-settings", &quiet, Icon::Tune)
                .size(CONTROL_H)
                .icon_size(14.0)
                .tooltip("Ajustes del tablero")
                .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                    app.open_board_settings(window, cx);
                }))
        });
        let title = fit.title.then(|| {
            div()
                .flex_none()
                .h(px(CONTROL_H))
                .flex()
                .items_center()
                .mr(px(4.0))
                .text_size(px(theme.typography.ui_size_xl))
                .font_weight(FontWeight::SEMIBOLD)
                .child("Tareas")
        });
        let left = group().children(title).children(scopes).child(switch);
        let search = div()
            .min_w_0()
            .map(|d| match fit.search {
                Some(w) => d.w(px(w)).flex_none(),
                None => d.flex_1(),
            })
            .child(self.tasks.filter_field.clone());
        let right = group()
            .justify_end()
            .when(fit.two_rows, |d| d.w_full())
            .when(!fit.two_rows, |d| d.flex_1())
            .child(search)
            .children(grouping)
            .child(filters)
            .children(settings)
            .child(
                Button::primary("task-new", &theme, "Nueva tarea").on_click(cx.listener(
                    |app, _: &ClickEvent, window, cx| {
                        app.new_task(window, cx);
                    },
                )),
            );
        div()
            .debug_selector(|| "task-header".into())
            .flex_none()
            .w_full()
            .px(px(16.0))
            .py(px(8.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .when(fit.two_rows, |d| d.flex_col().items_start())
            .child(left)
            .child(right)
            .into_any_element()
    }
}
