//! Opening the task views, keeping their data current and writing to tasks.

use std::path::{Path, PathBuf};

use eco_tasks::{Actor, GroupBy, NewTask, Task, TaskError, TaskId, TaskPatch, TaskStore};
use gpui::{AppContext as _, Context, Entity, Focusable as _, Subscription, Window};
use mk_ui::toast::Toast;
use mk_ui::{TextField, TextFieldEvent};
use quetzal_vault::{NoteId, NoteKind};

use super::grouping;
use super::load;
use super::model::{self, PERSONAL};
use super::{Pending, TaskView};
use crate::app::QuetzalApp;
use crate::service;

pub const NOW_ERROR: &str = "Las tareas todavía se están cargando";

/// The field under the board header that adds tasks to one column.
pub struct QuickAdd {
    pub column: String,
    pub field: Entity<TextField>,
    _events: Subscription,
}

pub fn now() -> String {
    quetzal_mcp::now()
}

/// The folder of a scope, refusing a link or junction planted on the way.
pub fn checked_dir(vault: &Path, project: Option<&Path>) -> Result<PathBuf, String> {
    match project {
        Some(project) => quetzal_mcp::plain_dir(project, &[".selachi", "notes", "tareas"]),
        None => quetzal_mcp::plain_dir(vault, &["Tareas"]),
    }
}

impl QuetzalApp {
    pub fn open_tasks(
        &mut self,
        view: Option<TaskView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.leave_detail(cx) {
            return;
        }
        self.save_active(cx);
        if let Some(view) = view {
            self.settings.tasks.view = view;
        }
        if !self.tasks.open {
            // The last board, else the project of the open note.
            self.tasks.scope = match self.settings.tasks.board.as_str() {
                "" => self.scope_of_note(),
                key => key.to_string(),
            };
            self.tasks.board_file = None;
        }
        self.tasks.open = true;
        self.tasks.menu = None;
        self.tasks.form = None;
        self.graph_open = false;
        self.plans_open = false;
        self.leave_canvases(cx);
        self.graph.update(cx, |g, _| g.release());
        self.settings_view = None;
        self.palette = None;
        self.close_completion(cx);
        window.focus(&self.focus);
        self.reload_tasks(cx);
        self.relayout(cx);
        self.persist();
    }

    fn scope_of_note(&self) -> String {
        let found = self.tabs.active().and_then(|tab| {
            let vault = self.service.as_ref()?.read();
            let note = vault.get(&tab.id)?;
            vault.project_folder(note.root).map(load::scope_key)
        });
        found.unwrap_or_else(|| PERSONAL.into())
    }

    pub fn toggle_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tasks.open && self.settings_view.is_none() {
            self.close_tasks(window, cx);
        } else {
            self.open_tasks(None, window, cx);
        }
    }

    /// `false` when the open task has unsaved text that cannot be written yet.
    pub fn close_tasks(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.tasks.open {
            return true;
        }
        if !self.leave_detail(cx) {
            return false;
        }
        self.tasks.open = false;
        self.tasks.menu = None;
        self.tasks.quick = None;
        self.tasks.form = None;
        self.close_completion(cx);
        self.focus_editor(window, cx);
        cx.notify();
        true
    }

    /// Reads the tasks again, off the UI thread. Only while the views are open: nothing is
    /// worked out for a board nobody sees.
    pub fn reload_tasks(&mut self, cx: &mut Context<Self>) {
        if !self.tasks.open {
            self.tasks.loaded = false;
            return;
        }
        let Some(service) = &self.service else {
            return;
        };
        let (shared, vault_dir) = (service.shared(), self.vault_dir.clone());
        let work =
            cx.background_spawn(async move { load::load(&service::read(&shared), &vault_dir) });
        // A newer load replaces (and so cancels) an older one.
        self.tasks.load_task = Some(cx.spawn(async move |this, cx| {
            let data = work.await;
            // A failed update means the window is gone.
            let _ = this.update(cx, |app, cx| {
                if app.tasks.data.scope(&app.tasks.scope).is_none()
                    && data.scope(&app.tasks.scope).is_none()
                {
                    app.tasks.scope = PERSONAL.into();
                }
                app.tasks.data = data;
                app.tasks.loaded = true;
                app.relayout(cx);
                app.refresh_detail(cx);
                app.open_demo(cx);
            });
        }));
    }

    /// Development: see [`crate::app::Demo`].
    pub(crate) fn seed_board(
        &mut self,
        board: Option<String>,
        task: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if board.is_none() && task.is_none() {
            return;
        }
        self.tasks.demo = Some((board.unwrap_or_default(), task));
        let window = self.window_handle();
        cx.defer(move |cx| {
            // A failed update means the window is gone.
            let _ = window.update(cx, |app, window, cx| {
                let view = match app.tasks.demo.as_ref().map(|d| d.0.as_str()) {
                    Some("list") => TaskView::List,
                    Some("mine") => TaskView::Mine,
                    _ => TaskView::Board,
                };
                app.open_tasks(Some(view), window, cx);
            });
        });
    }

    fn open_demo(&mut self, cx: &mut Context<Self>) {
        let Some((board, task)) = self.tasks.demo.take() else {
            return;
        };
        let window = self.window_handle();
        cx.defer(move |cx| {
            let _ = window.update(cx, |app, window, cx| {
                if let Some(title) = task {
                    let found = app
                        .tasks
                        .layout
                        .items
                        .iter()
                        .find(|i| i.task.title == title);
                    if let Some(task) = found.map(|i| i.task.clone()) {
                        app.open_detail(task, window, cx);
                    }
                } else if board == "settings" {
                    app.open_board_settings(window, cx);
                }
            });
        });
    }

    pub fn set_task_view(&mut self, view: TaskView, cx: &mut Context<Self>) {
        self.settings.tasks.view = view;
        self.tasks.selected = 0;
        self.tasks.quick = None;
        self.persist();
        self.relayout(cx);
    }

    pub fn show_scope(&mut self, key: String, cx: &mut Context<Self>) {
        self.tasks.scope = key.clone();
        self.tasks.board_file = None;
        self.tasks.quick = None;
        self.tasks.menu = None;
        self.settings.tasks.board = key;
        self.persist();
        self.relayout(cx);
    }

    pub fn toggle_task_menu(&mut self, id: &str, cx: &mut Context<Self>) {
        let open = self.tasks.menu.as_ref().is_some_and(|m| m == id);
        self.tasks.menu = (!open).then(|| id.to_string().into());
        cx.notify();
    }

    pub fn close_task_menu(&mut self, cx: &mut Context<Self>) {
        if self.tasks.menu.take().is_some() {
            cx.notify();
        }
    }

    pub fn set_filter(&mut self, change: impl FnOnce(&mut model::Filter), cx: &mut Context<Self>) {
        change(&mut self.tasks.filter);
        self.tasks.menu = None;
        self.tasks.selected = 0;
        self.relayout(cx);
    }

    pub fn clear_filter(&mut self, cx: &mut Context<Self>) {
        self.tasks
            .filter_field
            .update(cx, |f, cx| f.set_text("", cx));
        self.set_filter(|f| *f = model::Filter::default(), cx);
    }

    /// Opens a note that is a task or a board in its view. `false` for any other note.
    pub(crate) fn open_as_task_view(
        &mut self,
        id: &NoteId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(service) = self.service.clone() else {
            return false;
        };
        let (task, board, scope) = {
            let vault = service.read();
            let Some(note) = vault.get(id) else {
                return false;
            };
            let board = (note.kind == NoteKind::Board
                && eco_tasks::Board::read(note.path()).is_ok())
            .then(|| note.path().to_path_buf());
            let scope = vault
                .project_folder(note.root)
                .map_or_else(|| PERSONAL.to_string(), load::scope_key);
            (note.task().cloned(), board, scope)
        };
        if let Some(path) = board {
            self.show_board_file(path, scope, window, cx);
            return true;
        }
        let Some(task) = task else {
            return false;
        };
        self.open_tasks(None, window, cx);
        self.open_detail(task, window, cx);
        true
    }

    pub(crate) fn show_board_file(
        &mut self,
        path: PathBuf,
        scope: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tasks(Some(TaskView::Board), window, cx);
        // A board of the vault may be about a project.
        let known = self.tasks.data.boards.iter().find(|b| b.path == path);
        self.tasks.scope = known.map_or(scope, |b| b.scope.clone());
        self.tasks.board_file = Some(path);
        self.relayout(cx);
    }

    /// The data's scope for a task of `dir`.
    pub(crate) fn scope_of_dir(&self, dir: &Path) -> Option<&model::Scope> {
        self.tasks
            .data
            .scopes
            .iter()
            .find(|s| crate::settings::same_folder(&s.dir, dir))
    }

    /// Writes to the tasks of `dir` on its own thread. `optimistic` changes show at once and are
    /// taken back if the write fails; `done` runs with what was written.
    pub(crate) fn task_write(
        &mut self,
        dir: PathBuf,
        optimistic: Vec<(TaskId, TaskPatch)>,
        job: impl FnOnce(&TaskStore) -> Result<Vec<Task>, TaskError> + Send + 'static,
        done: impl FnOnce(&mut Self, &[Task], &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.tasks.seq += 1;
        let seq = self.tasks.seq;
        for (id, patch) in optimistic {
            self.tasks.pending.push(Pending {
                seq,
                dir: dir.clone(),
                id,
                patch,
            });
        }
        let result = self.tasks.writers.run(&dir, job);
        self.relayout(cx);
        cx.spawn(async move |this, cx| {
            let result = result.await;
            let _ = this.update(cx, |app, cx| {
                app.tasks.pending.retain(|p| p.seq != seq);
                match result {
                    Ok(Ok(written)) => {
                        app.take_written(&written);
                        app.relayout(cx);
                        app.index_written(written.iter().map(|t| t.path.clone()).collect(), cx);
                        done(app, &written, cx);
                        app.refresh_detail(cx);
                    }
                    Ok(Err(e)) => app.write_failed(&e.to_string(), cx),
                    Err(_) => app.write_failed("el hilo de escritura terminó", cx),
                }
            });
        })
        .detach();
    }

    pub(crate) fn write_failed(&mut self, error: &str, cx: &mut Context<Self>) {
        self.relayout(cx);
        self.refresh_detail(cx);
        self.toast(
            Toast::error(format!("No se pudo guardar: {error}. No se cambió nada.")),
            cx,
        );
    }

    /// Puts what the store returned in the data, ahead of the index.
    pub(crate) fn take_written(&mut self, written: &[Task]) {
        // A load still on its way may have read before this write, and would move the card back
        // and forth. Whoever calls this updates the index, which loads again.
        if !written.is_empty() && self.tasks.loaded {
            self.tasks.load_task = None;
        }
        for task in written {
            let dir = task.path.parent().unwrap_or_else(|| Path::new(""));
            let scope = self
                .scope_of_dir(dir)
                .map_or_else(|| PERSONAL.to_string(), |s| s.key.clone());
            let items = &mut self.tasks.data.items;
            let found = items
                .iter_mut()
                .find(|i| i.task.id == task.id && crate::settings::same_folder(i.dir(), dir));
            match found {
                Some(item) => *item = model::Item::new(item.scope.clone(), task.clone()),
                None => items.push(model::Item::new(scope, task.clone())),
            }
        }
        if !written.is_empty() {
            model::mark_blocked(&mut self.tasks.data.items);
        }
    }

    /// Brings the index up to date with files written outside it, then refreshes what shows.
    pub(crate) fn index_written(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let done = service.submit(move |vault| vault.apply_changes(&paths));
        cx.spawn(async move |this, cx| {
            let Ok(changes) = done.await else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                // The watcher may have told us first; the views must still be current.
                if changes.is_empty() {
                    app.after_write(cx);
                } else {
                    app.on_changes(&changes, cx);
                }
            });
        })
        .detach();
    }

    pub fn patch_task(
        &mut self,
        dir: PathBuf,
        id: TaskId,
        patch: TaskPatch,
        cx: &mut Context<Self>,
    ) {
        let (job_id, job_patch) = (id.clone(), patch.clone());
        let board = self.tasks.board();
        self.task_write(
            dir,
            vec![(id, patch)],
            move |store| {
                store
                    .update(&job_id, job_patch, &Actor::User, &board, &now())
                    .map(|t| vec![t])
            },
            |_, _, _| {},
            cx,
        );
    }

    /// The field that adds tasks to `column` of the board shown.
    pub fn start_quick_add(&mut self, column: &str, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.new_field("Título de la tarea", cx);
        let events = cx.subscribe_in(&field, window, |app, _, event, window, cx| match event {
            TextFieldEvent::Submit => app.confirm_quick_add(cx),
            TextFieldEvent::Cancel => app.cancel_quick_add(window, cx),
            _ => {}
        });
        window.focus(&field.focus_handle(cx));
        // "Otras" is not a status.
        let column = if column == model::OTHER {
            self.first_column()
        } else {
            column.to_string()
        };
        self.tasks.quick = Some(QuickAdd {
            column,
            field,
            _events: events,
        });
        cx.notify();
    }

    pub fn cancel_quick_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.tasks.quick = None;
        window.focus(&self.focus);
        cx.notify();
    }

    /// "Nueva tarea": the board with the field of its first column.
    pub fn new_task(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_tasks(Some(TaskView::Board), window, cx);
        let first = self.first_column();
        self.start_quick_add(&first, window, cx);
    }

    /// Where "Nueva tarea" puts it: the first status, or no value for the grouped property.
    fn first_column(&self) -> String {
        let board = self.tasks.board();
        if board.view.group_by != GroupBy::Status {
            return grouping::NONE.into();
        }
        let first = board.columns.first().map(|c| c.id.clone());
        first.unwrap_or_else(|| "todo".into())
    }

    pub fn confirm_quick_add(&mut self, cx: &mut Context<Self>) {
        let Some(quick) = &self.tasks.quick else {
            return;
        };
        let title = quick.field.read(cx).text().trim().to_string();
        if title.is_empty() {
            return;
        }
        let (column, field) = (quick.column.clone(), quick.field.clone());
        let board = self.tasks.board();
        let group = board.view.group_by;
        let mut new = NewTask {
            title,
            status: (group != GroupBy::Status)
                .then(|| board.columns.first().map(|c| c.id.clone()))
                .flatten(),
            // So that it shows on a board that filters.
            tags: board.filter.tags.clone(),
            plan: board.filter.plan.clone(),
            ..NewTask::default()
        };
        let value = if group == GroupBy::Status {
            Some(column)
        } else {
            let columns = &self.tasks.layout.columns;
            columns
                .iter()
                .find(|c| c.id == column)
                .and_then(|c| c.value.clone())
        };
        grouping::new_in(group, value.as_deref(), &mut new);
        if self.create_tasks(self.tasks.scope.clone(), new, |_, _, _| {}, cx) {
            field.update(cx, |f, cx| f.set_text("", cx));
        }
    }

    /// Creates a task in a scope, giving its project an identity if it had none. `false` when
    /// the scope is not known yet.
    pub(crate) fn create_tasks(
        &mut self,
        scope: String,
        new: NewTask,
        done: impl FnOnce(&mut Self, &[Task], &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(scope) = self.tasks.data.scope(&scope).cloned() else {
            self.toast(Toast::warning(NOW_ERROR), cx);
            return false;
        };
        let vault = self.vault_dir.clone();
        self.task_write(
            scope.dir.clone(),
            Vec::new(),
            move |store| {
                checked_dir(&vault, scope.project.as_deref()).map_err(TaskError::Invalid)?;
                if let Some(project) = &scope.project {
                    quetzal_mcp::ensure_project_id(project, &scope.name);
                }
                store.create(vec![new], &Actor::User, &now())
            },
            done,
            cx,
        );
        true
    }
}
