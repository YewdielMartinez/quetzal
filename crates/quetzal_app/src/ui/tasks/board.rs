//! The board: `mk_ui::KanbanBoard` with Quetzal's cards.

use std::rc::Rc;

use eco_tasks::{BoardView, CardField, ColumnWidth, Density};
use gpui::{
    div, prelude::*, px, AnyElement, ClickEvent, Context, FontWeight, IntoElement, MouseButton,
    SharedString, WeakEntity,
};
use mk_theme::Theme;
use mk_ui::{
    Button, ButtonSize, KanbanBoard, KanbanCard, KanbanCardInfo, KanbanColumn, KanbanMove, Menu,
};

use super::chips::neutral;
use super::{choice, fact, priority_color, tone_color};
use crate::app::QuetzalApp;
use crate::icons::{self, AppIcon};
use crate::tasks::grouping::ColumnView;
use crate::tasks::model::{self, date_label, priority_label, Item};
use crate::tasks::{open, Layout};

const TAGS: usize = 3;

fn column_px(width: ColumnWidth) -> f32 {
    match width {
        ColumnWidth::Narrow => 220.0,
        ColumnWidth::Normal => 264.0,
        ColumnWidth::Wide => 340.0,
    }
}

/// What every card of a frame shares: today and now, and how the board shows cards.
#[derive(Clone)]
struct When {
    today: eco_tasks::Date,
    now: String,
    view: BoardView,
}

fn card(theme: &Theme, app: &WeakEntity<QuetzalApp>, item: &Item, when: &When) -> AnyElement {
    let c = theme.colors;
    let task = &item.task;
    let done = model::is_done(&task.status);
    let shows = |field| when.view.shows(field);
    let compact = when.view.density == Density::Compact;
    let mut facts = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.0))
        .text_size(px(theme.typography.ui_size_xs));
    let mut any = false;
    if let Some(priority) = task.priority.filter(|_| shows(CardField::Priority)) {
        let color = priority_color(theme, priority);
        facts = facts.child(fact(
            AppIcon::Priority,
            priority_label(Some(priority)),
            color,
        ));
        any = true;
    }
    if let Some(due) = task.due.filter(|_| shows(CardField::Due)) {
        let late = !done && due < when.today;
        let color = if late { c.error } else { c.muted };
        let label = date_label(due, when.today);
        let label = if late {
            format!("Vencida · {label}")
        } else {
            label
        };
        facts = facts.child(fact(AppIcon::Due, label, color.into()));
        any = true;
    }
    if item.blocked && !done {
        facts = facts.child(fact(AppIcon::TaskBlocked, "Bloqueada", c.warning.into()));
        any = true;
    }
    if let Some((checked, total)) = item.progress.filter(|_| shows(CardField::Subtasks)) {
        facts = facts.child(fact(
            AppIcon::Checklist,
            format!("{checked}/{total}"),
            c.muted.into(),
        ));
        any = true;
    }
    let chat = task
        .links
        .iter()
        .find(|l| shows(CardField::Links) && l.contains("selachi://chat/"))
        .map(|l| l.trim_matches(['[', ']']).to_string());
    if let Some(chat) = chat {
        let app = app.clone();
        any = true;
        facts = facts.child(
            div()
                .id(SharedString::from(format!("chat-{}", task.id)))
                .flex_none()
                .rounded(px(4.0))
                .px(px(3.0))
                .hover(move |s| s.bg(c.surface_2))
                .tooltip(mk_ui::Tooltip::text(theme, "Abrir el chat en Selachi"))
                // The card must not take it as its own press.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    let url = format!("app:{chat}");
                    let _ = app.update(cx, |app, cx| app.follow_link(&url, window, cx));
                })
                .child(icons::icon(AppIcon::LinkSelachi, 12.0, c.muted)),
        );
    }
    let others = task
        .links
        .iter()
        .filter(|l| !l.contains("selachi://chat/"))
        .count();
    if others > 0 && shows(CardField::Links) {
        any = true;
        facts = facts.child(fact(AppIcon::Backlinks, others.to_string(), c.muted.into()));
    }
    let tags = (!task.tags.is_empty() && shows(CardField::Tags)).then(|| {
        let extra = task.tags.len().saturating_sub(TAGS);
        div()
            .flex()
            .flex_wrap()
            .gap(px(4.0))
            .text_size(px(theme.typography.ui_size_xs))
            .text_color(c.muted)
            .children(task.tags.iter().take(TAGS).map(|tag| {
                div()
                    .px(px(6.0))
                    .rounded(px(5.0))
                    .bg(c.surface_2)
                    .child(tag.clone())
            }))
            .when(extra > 0, |d| d.child(format!("+{extra}")))
    });
    let holder = task
        .agent
        .as_ref()
        .filter(|_| !done && shows(CardField::Agent));
    let agent = holder.map(|agent| {
        let last = task.log.last().map(|e| e.text.clone()).unwrap_or_default();
        let stale = model::is_stale(task, &when.now);
        let color = if stale { c.warning } else { c.muted };
        let line = if stale {
            format!("{agent} · Sin actividad")
        } else if last.is_empty() {
            agent.clone()
        } else {
            format!("{agent} · {last}")
        };
        div()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(4.0))
            .text_size(px(theme.typography.ui_size_xs))
            .text_color(color)
            .child(icons::icon(AppIcon::Claimed, 11.0, color))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(line),
            )
    });
    div()
        .flex()
        .flex_col()
        .gap(px(if compact { 2.0 } else { 6.0 }))
        .child(
            div()
                .min_w_0()
                .when(compact, |d| {
                    d.overflow_hidden().whitespace_nowrap().text_ellipsis()
                })
                .line_height(px(18.0))
                .font_weight(FontWeight::MEDIUM)
                .when(done, |d| d.text_color(c.muted))
                .child(task.title.clone()),
        )
        .when(any, |d| d.child(facts))
        .children(tags)
        .children(agent)
        .into_any_element()
}

/// A column's id and title.
type Mover = (String, String);

/// "⋯" on a card: every column, also the hidden ones.
fn move_menu(
    theme: &Theme,
    app: &WeakEntity<QuetzalApp>,
    info: &KanbanCardInfo,
    movers: &[Mover],
    open: Option<&SharedString>,
) -> AnyElement {
    let quiet = neutral(*theme);
    let id = SharedString::from(format!("move-{}", info.id));
    let is_open = open == Some(&id);
    let items = movers
        .iter()
        .map(|(to, title)| {
            let (card, from) = (info.id.clone(), info.column.clone());
            let to = SharedString::from(to.clone());
            choice(
                app,
                to.clone(),
                title.clone(),
                to == from,
                move |app, _, cx| {
                    let m = KanbanMove {
                        card: card.clone(),
                        from: from.clone(),
                        to: to.clone(),
                        before: None,
                        after: None,
                    };
                    if m.from != m.to {
                        app.move_card(&m, cx);
                    }
                },
            )
        })
        .collect::<Vec<_>>();
    let (toggle, dismiss, toggled) = (app.clone(), app.clone(), id.clone());
    let trigger = Button::ghost(SharedString::from(format!("{id}-button")), &quiet, "⋯")
        .size(ButtonSize::Sm)
        .tooltip("Mover a…")
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            let _ = toggle.update(cx, |app, cx| app.toggle_task_menu(&toggled, cx));
        });
    div()
        .flex_none()
        // The card must not take it as its own press.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            Menu::new(id, &quiet)
                .open(is_open)
                .on_dismiss(move |_, cx| {
                    let _ = dismiss.update(cx, |app, cx| app.close_task_menu(cx));
                })
                .trigger(trigger)
                .items(if is_open { items } else { Vec::new() }),
        )
        .into_any_element()
}

impl QuetzalApp {
    pub(super) fn render_board(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let c = theme.colors;
        let layout: Rc<Layout> = self.tasks.layout.clone();
        let view = self.tasks.board().view;
        let visible: Vec<&ColumnView> = layout
            .columns
            .iter()
            .filter(|col| !view.hide_empty || !col.cards.is_empty())
            .collect();
        let hidden = layout.columns.len() - visible.len();
        // With columns out of sight a card needs another way to reach them.
        let movers: Rc<Vec<Mover>> = Rc::new(if hidden == 0 {
            Vec::new()
        } else {
            layout
                .columns
                .iter()
                .filter(|col| col.id != model::OTHER)
                .map(|col| (col.id.clone(), col.title.clone()))
                .collect()
        });
        let columns = visible
            .iter()
            .map(|col| {
                KanbanColumn::new(col.id.clone(), col.title.clone())
                    .accent(tone_color(&theme, col.tone))
            })
            .collect();
        let cards = visible
            .iter()
            .flat_map(|col| {
                let layout = &layout;
                col.cards
                    .iter()
                    .map(move |&i| KanbanCard::new(layout.card_ids[i].clone(), col.id.clone()))
            })
            .collect();
        let empty = layout.columns.iter().all(|col| col.cards.is_empty());
        let note = (hidden > 0).then(|| {
            let names: Vec<&str> = layout
                .columns
                .iter()
                .filter(|col| col.cards.is_empty())
                .map(|col| col.title.as_str())
                .collect();
            div()
                .flex_none()
                .px(px(16.0))
                .pb(px(6.0))
                .text_size(px(theme.typography.ui_size_xs))
                .text_color(c.muted)
                .child(format!(
                    "Ocultas por vacías: {}. Para llevar una tarea ahí usa «⋯» en su tarjeta.",
                    names.join(", ")
                ))
        });
        let hint = empty.then(|| {
            let text = if self.tasks.filter.is_empty() {
                "Aún no hay tareas. Pulsa «Añadir» al pie de una columna o «Nueva tarea»."
            } else {
                "Ninguna tarea coincide con el filtro."
            };
            div()
                .flex_none()
                .px(px(16.0))
                .pb(px(6.0))
                .text_color(c.muted)
                .child(text)
        });
        let when = When {
            today: crate::tasks::today(),
            now: open::now(),
            view: view.clone(),
        };
        let weak = cx.weak_entity();
        let (drawn, app) = (layout.clone(), weak.clone());
        let (on_move, on_add, on_open) = (weak.clone(), weak.clone(), weak);
        // One state per scope: cards do not fly from one board to another.
        let id = format!("board-{}-{}", self.tasks.scope, view.group_by.as_str());
        let open_menu = self.tasks.menu.clone();
        let board = KanbanBoard::new(id, &theme, columns, cards, move |info, _, _| {
            let Some(&i) = drawn.by_card.get(&info.id) else {
                return div().into_any_element();
            };
            let body = card(&theme, &app, &drawn.items[i], &when);
            if movers.is_empty() || info.ghost {
                return body;
            }
            div()
                .flex()
                .items_start()
                .gap(px(4.0))
                .child(div().flex_1().min_w_0().child(body))
                .child(move_menu(&theme, &app, info, &movers, open_menu.as_ref()))
                .into_any_element()
        })
        .column_width(column_px(view.width))
        .add_label("Añadir")
        .on_move(move |m, _, cx| {
            let _ = on_move.update(cx, |app, cx| app.move_card(m, cx));
        })
        .on_open(move |id, window, cx| {
            let _ = on_open.update(cx, |app, cx| {
                if let Some(&index) = app.tasks.layout.by_card.get(id) {
                    app.open_item(index, window, cx);
                }
            });
        })
        .on_add(move |column, window, cx| {
            let _ = on_add.update(cx, |app, cx| app.start_quick_add(column, window, cx));
        });
        div()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .children(hint)
            .children(note)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .px(px(16.0))
                    .pb(px(4.0))
                    .child(board),
            )
            .into_any_element()
    }
}
