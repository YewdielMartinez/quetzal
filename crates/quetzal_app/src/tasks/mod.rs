//! Tasks and boards: the state of the task views and what they do. The rules and every write are
//! `eco_tasks`'; `ui/tasks` draws.

mod actions;
mod board_form;
pub mod convert;
mod detail;
pub mod friendly;
pub mod grouping;
pub mod load;
pub mod model;
mod moves;
pub mod open;
mod send;
pub mod subtasks;
pub mod write;

#[cfg(test)]
pub(crate) mod window_tests;

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use eco_tasks::{Board, TaskId, TaskPatch};
use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, SharedString, Subscription, Task,
    UniformListScrollHandle,
};
use mk_theme::Theme;
use mk_ui::{TextField, TextFieldEvent};
use serde::{Deserialize, Serialize};

pub use board_form::BoardForm;
pub use detail::{Detail, Pick};
pub use open::QuickAdd;

use self::grouping::ColumnView;
use self::load::Data;
use self::model::{Due, Filter, Item, PERSONAL};
use self::write::Writers;
use crate::app::QuetzalApp;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskView {
    #[default]
    Board,
    List,
    Mine,
}

impl TaskView {
    pub const ALL: [Self; 3] = [Self::Board, Self::List, Self::Mine];
}

/// The task views' part of the settings.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskPrefs {
    pub view: TaskView,
    /// The scope of the last board shown.
    pub board: String,
    /// New board files send finished work to "Hecha" instead of "En revisión".
    pub new_board_done: bool,
}

/// A change shown before its write has answered.
struct Pending {
    seq: u64,
    dir: PathBuf,
    id: TaskId,
    patch: TaskPatch,
}

/// What is on screen, worked out when the data, the filter or a pending change moves; rendering
/// only reads it.
#[derive(Default)]
pub struct Layout {
    pub items: Vec<Item>,
    pub columns: Vec<ColumnView>,
    pub mine: Vec<(Due, Vec<usize>)>,
    /// The id a card has on the board, per item, and back.
    pub card_ids: Vec<SharedString>,
    pub by_card: HashMap<SharedString, usize>,
}

pub struct TaskUi {
    pub open: bool,
    pub data: Data,
    pub loaded: bool,
    load_task: Option<Task<()>>,
    pub(crate) writers: Writers,
    pending: Vec<Pending>,
    seq: u64,
    /// The scope of the board and the list.
    pub scope: String,
    /// The board file opened by hand, else the scope's own.
    pub board_file: Option<PathBuf>,
    /// A change to a scope's board shown before its write has answered.
    pub board_draft: Option<(String, Board)>,
    pub layout: Rc<Layout>,
    pub filter: Filter,
    pub filter_field: Entity<TextField>,
    /// The open menu, by its id.
    pub menu: Option<SharedString>,
    pub quick: Option<QuickAdd>,
    pub detail: Option<Box<Detail>>,
    pub form: Option<BoardForm>,
    /// Keyboard focus and selected row of the list views.
    pub list_focus: FocusHandle,
    pub selected: usize,
    pub list_scroll: UniformListScrollHandle,
    /// Development: what to open once the data is there (`--open-board`, `--open-task`).
    demo: Option<(String, Option<String>)>,
    _filter_events: Subscription,
}

impl TaskUi {
    pub(crate) fn new(theme: Theme, cx: &mut Context<QuetzalApp>) -> Self {
        let filter_field = cx.new(|cx| TextField::new(theme, cx).placeholder("Filtrar tareas"));
        let events = cx.subscribe(&filter_field, |app, field, event, cx| {
            if matches!(event, TextFieldEvent::Changed) {
                app.tasks.filter.text = field.read(cx).text().to_string();
                app.relayout(cx);
            }
        });
        Self {
            open: false,
            data: Data::default(),
            loaded: false,
            load_task: None,
            writers: Writers::default(),
            pending: Vec::new(),
            seq: 0,
            scope: PERSONAL.into(),
            board_file: None,
            board_draft: None,
            layout: Rc::default(),
            filter: Filter::default(),
            filter_field,
            menu: None,
            quick: None,
            detail: None,
            form: None,
            list_focus: cx.focus_handle(),
            selected: 0,
            list_scroll: UniformListScrollHandle::new(),
            demo: None,
            _filter_events: events,
        }
    }

    /// The board shown: the opened file's, the scope's file, or the implicit one.
    pub fn board(&self) -> Board {
        if let Some((_, board)) = self.board_draft.as_ref().filter(|d| d.0 == self.scope) {
            return board.clone();
        }
        let file = match &self.board_file {
            Some(path) => self.data.boards.iter().find(|b| &b.path == path),
            None => self.data.board_of(&self.scope),
        };
        file.map_or_else(Board::default, |f| f.board.clone())
    }

    /// The description editor of the open task.
    pub fn editor(&self) -> Option<Entity<TextField>> {
        self.detail
            .as_ref()
            .filter(|_| self.open && self.form.is_none())
            .map(|d| d.editor.clone())
    }
}

fn apply(patch: &TaskPatch, task: &mut eco_tasks::Task) {
    if let Some(status) = &patch.status {
        task.status.clone_from(status);
    }
    if let Some(order) = patch.order {
        task.order = order;
    }
    if let Some(priority) = patch.priority {
        task.priority = priority;
    }
    if let Some(due) = patch.due {
        task.due = due;
    }
    if let Some(tags) = &patch.tags {
        task.tags.clone_from(tags);
    }
    if let Some(plan) = &patch.plan {
        task.plan.clone_from(plan);
    }
    if let Some(list) = &patch.blocked_by {
        task.blocked_by.clone_from(list);
    }
    if let Some(links) = &patch.links {
        task.links.clone_from(links);
    }
}

/// Builds what the views show from the data, the filter and the unconfirmed changes.
fn layout(ui: &TaskUi) -> Layout {
    let mut items = ui.data.items.clone();
    for pending in &ui.pending {
        let found = items.iter_mut().find(|i| {
            i.task.id == pending.id && crate::settings::same_folder(i.dir(), &pending.dir)
        });
        if let Some(item) = found {
            apply(&pending.patch, &mut item.task);
        }
    }
    if !ui.pending.is_empty() {
        model::mark_blocked(&mut items);
    }
    let columns = grouping::columns(&items, &ui.scope, &ui.board(), &ui.filter, &ui.data.plans);
    let mine = model::mine(&items, &ui.filter, today());
    let mut by_card = HashMap::with_capacity(items.len());
    let card_ids = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            // A repeated id (two folders, or a copied file) still gets a card of its own.
            let mut card = SharedString::from(item.task.id.to_string());
            if by_card.contains_key(&card) {
                card = format!("{}~{index}", item.task.id).into();
            }
            by_card.insert(card.clone(), index);
            card
        })
        .collect();
    Layout {
        items,
        columns,
        mine,
        card_ids,
        by_card,
    }
}

/// The editor theme with the interface font: a task's description reads as text, not as code.
pub(crate) fn prose(mut theme: Theme) -> Theme {
    theme.typography.mono_family = theme.typography.ui_family;
    theme
}

pub fn today() -> eco_tasks::Date {
    let (year, month, day) = crate::app::today();
    eco_tasks::Date {
        year,
        month: month as u8,
        day: day as u8,
    }
}

impl QuetzalApp {
    pub(crate) fn relayout(&mut self, cx: &mut Context<Self>) {
        self.tasks.layout = Rc::new(layout(&self.tasks));
        self.tasks.selected = self.tasks.selected.min(self.tasks.layout.items.len());
        cx.notify();
    }

    /// The editor that typing helps act on: the open task's description, else the note's.
    pub(crate) fn active_editor(&self, _: &App) -> Option<Entity<TextField>> {
        if self.tasks.open {
            return self.tasks.editor();
        }
        self.tabs.active().map(|t| t.editor.clone())
    }
}

impl QuetzalApp {
    /// Esc in the task views closes what is on top. `false` when there is nothing to close.
    pub(crate) fn escape_tasks(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.tasks.form.is_some() {
            return self.close_board_settings(cx);
        }
        if self
            .tasks
            .detail
            .as_ref()
            .is_some_and(|d| d.picker.is_some())
        {
            self.close_picker(window, cx);
            return true;
        }
        if self.tasks.quick.is_some() {
            self.cancel_quick_add(window, cx);
            return true;
        }
        if self.tasks.detail.is_some() {
            self.close_detail(window, cx);
            return true;
        }
        false
    }

    pub(crate) fn retheme_tasks(&mut self, cx: &mut Context<Self>) {
        let theme = self.theme;
        let editor_theme = self.editor_theme();
        self.tasks
            .filter_field
            .update(cx, |f, cx| f.set_theme(theme, cx));
        if let Some(detail) = &self.tasks.detail {
            for field in [&detail.title, &detail.comment] {
                field.update(cx, |f, cx| f.set_theme(theme, cx));
            }
            let prose = prose(editor_theme);
            detail.editor.update(cx, |f, cx| f.set_theme(prose, cx));
            self.highlight(&detail.editor, cx);
        }
    }
}
