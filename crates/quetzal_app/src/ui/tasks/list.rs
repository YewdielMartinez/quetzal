//! The list of a board's tasks and "Mis tareas": rows under headings, virtualized.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    div, prelude::*, px, uniform_list, AnyElement, ClickEvent, Context, FontWeight, IntoElement,
    KeyDownEvent, ScrollStrategy, Window,
};

use super::{fact, priority_color};
use crate::app::QuetzalApp;
use crate::icons::{self, AppIcon};
use crate::tasks::model::{self, date_label, priority_label, Due};
use crate::tasks::TaskView;

const ROW_H: f32 = 32.0;
/// Narrower windows leave out the tags.
const TAGS_FROM: f32 = 1000.0;
/// Narrower windows leave out the status and the project.
const PLACE_FROM: f32 = 760.0;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Line {
    Head(String, usize, bool),
    /// Item index and its position among the task rows.
    Task(usize, usize),
}

impl QuetzalApp {
    fn list_lines(&self) -> Vec<Line> {
        let groups: Vec<(String, bool, Vec<usize>)> = match self.settings.tasks.view {
            TaskView::Mine => self
                .tasks
                .layout
                .mine
                .iter()
                .map(|(due, items)| (due.label().into(), *due == Due::Overdue, items.clone()))
                .collect(),
            _ => self
                .tasks
                .layout
                .columns
                .iter()
                .map(|c| (c.title.clone(), false, c.cards.clone()))
                .collect(),
        };
        let mut lines = Vec::new();
        let mut row = 0;
        for (title, late, items) in groups {
            if items.is_empty() {
                continue;
            }
            lines.push(Line::Head(title, items.len(), late));
            for item in items {
                lines.push(Line::Task(item, row));
                row += 1;
            }
        }
        lines
    }

    fn list_key(
        &mut self,
        lines: &[Line],
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows: Vec<(usize, usize)> = lines
            .iter()
            .enumerate()
            .filter_map(|(at, l)| match l {
                Line::Task(item, _) => Some((at, *item)),
                Line::Head(..) => None,
            })
            .collect();
        let Some(last) = rows.len().checked_sub(1) else {
            return;
        };
        let selected = self.tasks.selected.min(last);
        let next = match event.keystroke.key.as_str() {
            "up" => selected.saturating_sub(1),
            "down" => (selected + 1).min(last),
            "home" => 0,
            "end" => last,
            "enter" | "space" => {
                cx.stop_propagation();
                self.open_item(rows[selected].1, window, cx);
                return;
            }
            _ => return,
        };
        cx.stop_propagation();
        self.tasks.selected = next;
        self.tasks
            .list_scroll
            .scroll_to_item(rows[next].0, ScrollStrategy::Center);
        cx.notify();
    }

    pub(super) fn render_task_list(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let lines = Rc::new(self.list_lines());
        if lines.is_empty() {
            let text = if !self.tasks.filter.is_empty() {
                "Ninguna tarea coincide con el filtro."
            } else if self.settings.tasks.view == TaskView::Mine {
                "No tienes tareas pendientes."
            } else {
                "Aún no hay tareas en este tablero."
            };
            return self.centered(text, None);
        }
        let width = f32::from(window.viewport_size().width);
        let (drawn, keys) = (lines.clone(), lines.clone());
        let list = uniform_list(
            "task-list",
            lines.len(),
            cx.processor(move |app, range: Range<usize>, window, cx| {
                let focused = app.tasks.list_focus.is_focused(window);
                range
                    .filter_map(|ix| {
                        drawn
                            .get(ix)
                            .map(|l| app.list_row(ix, l, width, focused, cx))
                    })
                    .collect()
            }),
        )
        .track_scroll(self.tasks.list_scroll.clone())
        .size_full();
        div()
            .id("task-list-box")
            .track_focus(&self.tasks.list_focus.clone().tab_stop(true))
            .on_key_down(cx.listener(move |app, event, window, cx| {
                app.list_key(&keys, event, window, cx);
            }))
            .flex_1()
            .min_h_0()
            .min_w_0()
            .px(px(16.0))
            .pb(px(8.0))
            .child(list)
            .into_any_element()
    }

    fn list_row(
        &self,
        ix: usize,
        line: &Line,
        width: f32,
        focused: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let c = theme.colors;
        let small = px(theme.typography.ui_size_xs);
        let (index, row) = match line {
            Line::Head(title, count, late) => {
                return div()
                    .id(("task-head", ix))
                    .h(px(ROW_H))
                    .w_full()
                    .flex()
                    .items_end()
                    .gap(px(8.0))
                    .pb(px(4.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(*late, |d| d.text_color(c.error))
                    .child(title.clone())
                    .child(
                        div()
                            .text_size(small)
                            .text_color(c.muted)
                            .child(count.to_string()),
                    )
                    .into_any_element();
            }
            Line::Task(index, row) => (*index, *row),
        };
        let Some(item) = self.tasks.layout.items.get(index) else {
            return div().into_any_element();
        };
        let task = &item.task;
        let today = crate::tasks::today();
        let done = model::is_done(&task.status);
        let mine = self.settings.tasks.view == TaskView::Mine;
        let place = (mine && width >= PLACE_FROM).then(|| {
            let name = self
                .tasks
                .data
                .scope(&item.scope)
                .map_or_else(String::new, |s| s.name.clone());
            let status = self
                .tasks
                .board()
                .column_of(&task.status)
                .map_or_else(|| task.status.clone(), |col| col.title.clone());
            div()
                .flex_none()
                .max_w(px(220.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(small)
                .text_color(c.muted)
                .child(format!("{name} · {status}"))
        });
        let tags = (width >= TAGS_FROM && !task.tags.is_empty()).then(|| {
            div()
                .flex_none()
                .max_w(px(200.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .text_size(small)
                .text_color(c.muted)
                .child(
                    task.tags
                        .iter()
                        .map(|t| format!("#{t}"))
                        .collect::<Vec<_>>()
                        .join(" "),
                )
        });
        let priority = task.priority.map(|p| {
            fact(
                AppIcon::Priority,
                priority_label(Some(p)),
                priority_color(&theme, p),
            )
            .text_size(small)
        });
        let due = task.due.map(|d| {
            let color = if !done && d < today { c.error } else { c.muted };
            fact(AppIcon::Due, date_label(d, today), color.into()).text_size(small)
        });
        let selected = focused && self.tasks.selected == row;
        let glyph = if done {
            AppIcon::TaskDone
        } else if item.blocked {
            AppIcon::TaskBlocked
        } else {
            AppIcon::Task
        };
        div()
            .id(("task-row", ix))
            .h(px(ROW_H))
            .w_full()
            .flex()
            .items_center()
            .gap(px(10.0))
            .px(px(8.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(if selected {
                theme.focus_ring()
            } else {
                gpui::transparent_black().into()
            })
            .cursor_pointer()
            .hover(move |s| s.bg(c.surface_2))
            .child(icons::icon(glyph, 14.0, c.muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .when(done, |d| d.text_color(c.muted))
                    .child(task.title.clone()),
            )
            .children(place)
            .children(tags)
            .children(priority)
            .children(due)
            .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                app.tasks.selected = row;
                app.open_item(index, window, cx);
            }))
            .into_any_element()
    }
}
