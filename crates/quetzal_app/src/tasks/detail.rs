//! The open task: its fields, its description and what it is linked to.
//!
//! The description is edited like a note ([`Document`]): a change on disk reloads it while
//! nothing is unsaved, and otherwise asks which text to keep.

use std::path::{Path, PathBuf};
use std::time::Duration;

use eco_tasks::{Actor, Task, TaskError, TaskId, TaskPatch};
use gpui::{AppContext as _, Context, Entity, ScrollHandle, Subscription, Window};
use mk_ui::toast::Toast;
use mk_ui::Calendar;
use mk_ui::{TextField, TextFieldEvent};
use quetzal_vault::{Link, LinkKind, NoteId};

use super::open::now;
use crate::app::QuetzalApp;
use crate::document::{normalize, Document, External};
use crate::service;

/// What the search field under a section adds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Link,
    Blocker,
    Tag,
    Subtask,
}

pub struct Picker {
    pub kind: Pick,
    pub field: Entity<TextField>,
    pub(super) _events: Subscription,
}

pub struct Detail {
    pub dir: PathBuf,
    pub id: TaskId,
    /// The task as last read.
    pub task: Task,
    /// Its file is gone.
    pub missing: bool,
    pub title: Entity<TextField>,
    pub editor: Entity<TextField>,
    pub comment: Entity<TextField>,
    pub picker: Option<Picker>,
    pub doc: Document,
    saving: usize,
    save_task: Option<gpui::Task<()>>,
    /// The task's note in the index, its links and who links to it.
    pub note: Option<NoteId>,
    pub links: Vec<Link>,
    pub incoming: Vec<(NoteId, String, LinkKind)>,
    context_task: Option<gpui::Task<()>>,
    pub calendar: Option<(Entity<Calendar>, Subscription)>,
    pub scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

/// The same description, whatever the line endings and trailing blank lines.
fn same(a: &str, b: &str) -> bool {
    normalize(a).trim_end() == normalize(b).trim_end()
}

/// Writes the description over `previous` only: a change nobody has seen is returned instead.
fn write_body(
    store: &eco_tasks::TaskStore,
    id: &TaskId,
    previous: &str,
    next: String,
) -> Result<Result<Task, String>, TaskError> {
    let current = store.get(id)?;
    if !same(&current.body, previous) && !same(&current.body, &next) {
        return Ok(Err(current.body));
    }
    let patch = TaskPatch {
        body: Some(next),
        ..TaskPatch::default()
    };
    // The board only rules over agents.
    store
        .update(id, patch, &Actor::User, &Default::default(), &now())
        .map(Ok)
}

impl QuetzalApp {
    pub fn open_detail(&mut self, task: Task, window: &mut Window, cx: &mut Context<Self>) {
        if !self.leave_detail(cx) {
            return;
        }
        let dir = task
            .path
            .parent()
            .map_or_else(PathBuf::new, Path::to_path_buf);
        let theme = self.theme;
        let title = cx.new(|cx| {
            TextField::new(theme, cx)
                .bare()
                .font_size(22.0)
                .line_height(30.0)
                .placeholder("Título")
        });
        title.update(cx, |f, cx| f.set_text(&task.title, cx));
        let comment = self.new_field("Escribe un comentario", cx);
        let doc = Document::new(&task.body);
        let editor = self.build_editor(
            &doc.editor_text(),
            0,
            false,
            "Describe la tarea. Usa / para listas, casillas y más",
            cx,
        );
        let prose = super::prose(self.editor_theme());
        editor.update(cx, |f, cx| f.set_theme(prose, cx));
        let subscriptions = vec![
            cx.subscribe(&title, |app, _, event, cx| match event {
                TextFieldEvent::Submit | TextFieldEvent::Blur => app.commit_title(cx),
                _ => {}
            }),
            cx.subscribe(&editor, |app, editor, event, cx| match event {
                TextFieldEvent::Changed => app.on_detail_edit(&editor, cx),
                TextFieldEvent::Blur => {
                    app.close_completion(cx);
                    app.save_detail(cx);
                }
                _ => {}
            }),
            cx.subscribe(&comment, |app, _, event, cx| {
                if matches!(event, TextFieldEvent::Submit) {
                    app.add_comment(cx);
                }
            }),
        ];
        self.tasks.quick = None;
        self.tasks.menu = None;
        self.tasks.detail = Some(Box::new(Detail {
            dir,
            id: task.id.clone(),
            task,
            missing: false,
            title,
            editor,
            comment,
            picker: None,
            doc,
            saving: 0,
            save_task: None,
            note: None,
            links: Vec::new(),
            incoming: Vec::new(),
            context_task: None,
            calendar: None,
            scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        }));
        window.focus(&self.focus);
        self.load_detail_links(cx);
        cx.notify();
    }

    /// Opens the task of a board or list row.
    pub fn open_item(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let task = self.tasks.layout.items.get(index).map(|i| i.task.clone());
        if let Some(task) = task {
            self.open_detail(task, window, cx);
        }
    }

    /// Back to the board. `false` when unsaved text keeps the task open.
    pub fn close_detail(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let left = self.leave_detail(cx);
        if left {
            window.focus(&self.focus);
            cx.notify();
        }
        left
    }

    /// Saves what is unsaved and drops the detail.
    pub(crate) fn leave_detail(&mut self, cx: &mut Context<Self>) -> bool {
        if self.tasks.detail.is_none() {
            return true;
        }
        self.commit_title(cx);
        if !self.flush_detail(cx) {
            return false;
        }
        self.close_completion(cx);
        self.tasks.detail = None;
        true
    }

    /// Writes the description and waits for it, for when the editor is about to go.
    pub(crate) fn flush_detail(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(detail) = &mut self.tasks.detail else {
            return true;
        };
        if detail.doc.in_conflict() || (detail.missing && detail.doc.dirty) {
            self.notify_user("Resuelve los cambios sin guardar de la tarea", cx);
            return false;
        }
        let text = detail.editor.read(cx).text().to_string();
        let previous = detail.doc.editor_text();
        let (id, dir) = (detail.id.clone(), detail.dir.clone());
        let writers = &mut self.tasks.writers;
        let mut written = None;
        let result = detail.doc.flush(&text, detail.saving > 0, |next| {
            let done = writers.run(&dir, move |store| write_body(store, &id, &previous, next));
            match futures::executor::block_on(done) {
                Ok(Ok(Ok(task))) => {
                    written = Some(task);
                    Ok(())
                }
                Ok(Ok(Err(_))) => Err("la descripción cambió en disco".to_string()),
                Ok(Err(e)) => Err(e.to_string()),
                Err(_) => Err("el hilo de escritura terminó".to_string()),
            }
        });
        match result {
            Ok(()) => {
                if let Some(task) = written {
                    let path = task.path.clone();
                    self.take_written(std::slice::from_ref(&task));
                    self.index_written(vec![path], cx);
                }
                true
            }
            Err(e) => {
                self.notify_user(format!("No se pudo guardar la tarea: {e}"), cx);
                self.refresh_detail(cx);
                false
            }
        }
    }

    fn on_detail_edit(&mut self, editor: &Entity<TextField>, cx: &mut Context<Self>) {
        let pause = Duration::from_millis(u64::from(self.settings.editor.autosave_ms));
        let text = editor.read(cx).text().to_string();
        let Some(detail) = self.tasks.detail.as_mut().filter(|d| &d.editor == editor) else {
            return;
        };
        detail.doc.edited(&text);
        // Replacing the task restarts the pause; without changes no timer exists.
        detail.save_task = detail.doc.dirty.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(pause).await;
                let _ = this.update(cx, |app, cx| app.save_detail(cx));
            })
        });
        self.highlight(editor, cx);
        self.edited_table(editor, cx);
        self.refresh_completion(editor, true, cx);
        cx.notify();
    }

    pub(crate) fn save_detail(&mut self, cx: &mut Context<Self>) {
        let Some(detail) = self.tasks.detail.as_mut().filter(|d| !d.missing) else {
            return;
        };
        let text = detail.editor.read(cx).text().to_string();
        let Some((previous, next)) = detail.doc.begin_save(&text) else {
            return;
        };
        detail.saving += 1;
        let (id, dir) = (detail.id.clone(), detail.dir.clone());
        let (job_id, job_previous) = (id.clone(), previous.clone());
        let done = self.tasks.writers.run(&dir, move |store| {
            write_body(store, &job_id, &job_previous, next)
        });
        cx.spawn(async move |this, cx| {
            let result = done.await;
            let _ = this.update(cx, |app, cx| app.body_saved(id, previous, result, cx));
        })
        .detach();
    }

    fn body_saved(
        &mut self,
        id: TaskId,
        previous: String,
        result: Result<
            Result<Result<Task, String>, TaskError>,
            futures::channel::oneshot::Canceled,
        >,
        cx: &mut Context<Self>,
    ) {
        let mut open = self.tasks.detail.as_mut().filter(|d| d.id == id);
        if let Some(detail) = open.as_mut() {
            detail.saving = detail.saving.saturating_sub(1);
        }
        match result {
            Ok(Ok(Ok(task))) => {
                let path = task.path.clone();
                self.take_written(std::slice::from_ref(&task));
                self.relayout(cx);
                self.index_written(vec![path], cx);
            }
            // It changed on disk meanwhile: the user picks.
            Ok(Ok(Err(disk))) => {
                if let Some(detail) = open {
                    detail.doc.save_failed(previous);
                    let text = detail.editor.read(cx).text().to_string();
                    let _ = detail.doc.external(&disk, &text);
                }
                cx.notify();
            }
            failed => {
                if let Some(detail) = open {
                    detail.doc.save_failed(previous);
                }
                let error = match failed {
                    Ok(Err(e)) => e.to_string(),
                    _ => "el hilo de escritura terminó".into(),
                };
                self.toast(
                    Toast::error(format!("No se pudo guardar la descripción: {error}")),
                    cx,
                );
                cx.notify();
            }
        }
    }

    /// Brings the open task up to the data without losing what is being typed.
    pub(crate) fn refresh_detail(&mut self, cx: &mut Context<Self>) {
        let Some(detail) = &self.tasks.detail else {
            return;
        };
        if !self.tasks.loaded {
            return;
        }
        let found = self.tasks.data.item(&detail.dir, &detail.id);
        let fresh = found.map(|i| i.task.clone());
        let Some(detail) = &mut self.tasks.detail else {
            return;
        };
        let Some(task) = fresh else {
            detail.missing = true;
            cx.notify();
            return;
        };
        detail.missing = false;
        let mut reload = None;
        // A write on its way makes the index look older than the editor.
        if detail.saving == 0 {
            let text = detail.editor.read(cx).text().to_string();
            if !same(&task.body, &detail.doc.editor_text()) {
                if let External::Reload(disk) = detail.doc.external(&task.body, &text) {
                    reload = Some(disk);
                }
            }
        }
        // Also after a rename that failed: the field must show the file's name again.
        let renamed = task.title != detail.task.title;
        detail.task = task;
        let (editor, title) = (detail.editor.clone(), detail.title.clone());
        let new_title = detail.task.title.clone();
        if let Some(disk) = reload {
            detail.save_task = None;
            editor.update(cx, |f, cx| f.set_text(&disk, cx));
            self.highlight(&editor, cx);
        }
        if renamed {
            title.update(cx, |f, cx| f.set_text(&new_title, cx));
        }
        self.load_detail_links(cx);
        cx.notify();
    }

    fn load_detail_links(&mut self, cx: &mut Context<Self>) {
        let Some(service) = &self.service else {
            return;
        };
        let shared = service.shared();
        let Some(detail) = &mut self.tasks.detail else {
            return;
        };
        let path = detail.task.path.clone();
        let work = cx.background_spawn(async move {
            let vault = service::read(&shared);
            let note = vault.notes().find(|n| n.path() == path.as_path())?;
            let id = note.id.clone();
            let incoming: Vec<(NoteId, String, LinkKind)> = vault
                .linked_from(&id)
                .into_iter()
                .filter_map(|i| {
                    let title = vault.get(&i.from)?.title().to_string();
                    Some((i.from, title, i.kind))
                })
                .collect();
            Some((vault.links_of(&id), incoming, id))
        });
        detail.context_task = Some(cx.spawn(async move |this, cx| {
            let found = work.await;
            let _ = this.update(cx, |app, cx| {
                if let (Some(detail), Some((links, incoming, id))) = (&mut app.tasks.detail, found)
                {
                    detail.links = links;
                    detail.incoming = incoming;
                    detail.note = Some(id);
                    cx.notify();
                }
            });
        }));
    }
}
