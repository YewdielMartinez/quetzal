//! Quick capture: one line at the end of today's note, or a personal task, from any view. The
//! field keeps its text until that is written.

use eco_journal::{capture, Day};
use eco_tasks::{Actor, NewTask, TaskError};
use gpui::{Context, Entity, FocusHandle, Focusable as _, Subscription, Window};
use mk_ui::toast::Toast;
use mk_ui::{TextField, TextFieldEvent, TypedEdit};

use super::{create, system_day, system_time};
use crate::app::QuetzalApp;
use crate::tasks::open::{checked_dir, now};

pub struct Capture {
    pub field: Entity<TextField>,
    pub task: bool,
    pub error: Option<String>,
    /// A write is on its way.
    pub busy: bool,
    /// What had the keys before.
    back: Option<FocusHandle>,
    _events: Subscription,
}

impl QuetzalApp {
    /// Ctrl+Shift+J. Over a dialog or anything else that holds the window it does nothing.
    pub fn open_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = &self.capture {
            return window.focus(&open.field.focus_handle(cx));
        }
        if self.service.is_none() || self.modal() {
            return;
        }
        if self.board_shown() {
            // The text being written on the board ends here, kept.
            self.canvas.view.update(cx, |view, cx| view.settle(cx));
        }
        self.close_completion(cx);
        self.journal.calendar = None;
        let back = window.focused(cx);
        let field = self.new_field("Anota algo…", cx);
        let events = cx.subscribe_in(&field, window, |app, _, event, window, cx| match event {
            TextFieldEvent::Submit => app.submit_capture(window, cx),
            TextFieldEvent::Cancel => app.close_capture(window, cx),
            _ => {}
        });
        window.focus(&field.focus_handle(cx));
        self.capture = Some(Capture {
            field,
            task: false,
            error: None,
            busy: false,
            back,
            _events: events,
        });
        cx.notify();
    }

    /// Esc. While a write is on its way the field stays.
    pub fn close_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.capture.as_ref().is_some_and(|c| c.busy) {
            return;
        }
        let Some(open) = self.capture.take() else {
            return;
        };
        match open.back {
            _ if self.board_shown() => self.focus_board(window, cx),
            Some(back) => window.focus(&back),
            None => self.focus_editor(window, cx),
        }
        cx.notify();
    }

    pub fn set_capture_task(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.capture {
            open.task = on;
            window.focus(&open.field.focus_handle(cx));
            cx.notify();
        }
    }

    pub fn submit_capture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.capture.as_mut().filter(|c| !c.busy) else {
            return;
        };
        let text = open.field.read(cx).text().trim().to_string();
        if text.is_empty() {
            return;
        }
        open.error = None;
        if open.task {
            self.capture_task(text, window, cx);
        } else {
            self.capture_line(system_day(), &text, window, cx);
        }
        cx.notify();
    }

    fn capture_failed(&mut self, error: String, cx: &mut Context<Self>) {
        match &mut self.capture {
            Some(open) => {
                open.busy = false;
                open.error = Some(error);
                cx.notify();
            }
            None => self.notify_user(error, cx),
        }
    }

    fn captured(&mut self, said: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.capture {
            open.busy = false;
        }
        self.close_capture(window, cx);
        self.toast(Toast::success(said), cx);
    }

    fn capture_line(
        &mut self,
        today: Day,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let diary = self.diary();
        self.refresh_from_disk(self.day_files(today, &diary), cx);
        let id = diary.note_of(&service.read(), today);
        let time = system_time();
        let open = id
            .as_ref()
            .and_then(|id| self.tabs.items().iter().position(|t| &t.id == id));
        if let Some(index) = open {
            return match self.capture_in_tab(index, &time, text, cx) {
                Ok(()) => self.captured("Anotado en la nota de hoy", window, cx),
                Err(e) => self.capture_failed(e, cx),
            };
        }
        let (dir, text) = (self.vault_dir.clone(), text.to_string());
        let done = service.submit(move |vault| {
            let id = create(vault, &dir, &diary, today)?;
            let body = vault.get(&id).ok_or("la nota desapareció")?.body();
            let body = capture(body, &time, &text);
            vault.save(&id, &body).map_err(|e| e.to_string())
        });
        if let Some(open) = &mut self.capture {
            open.busy = true;
        }
        cx.spawn_in(window, async move |this, cx| {
            let result = done
                .await
                .unwrap_or_else(|_| Err("el hilo de escritura terminó".into()));
            // A failed update means the window is gone.
            let _ = this.update_in(cx, |app, window, cx| {
                app.after_write(cx);
                match result {
                    Ok(()) => app.captured("Anotado en la nota de hoy", window, cx),
                    Err(e) => app.capture_failed(format!("No se pudo guardar: {e}"), cx),
                }
            });
        })
        .detach();
    }

    /// Through the editor, so that Ctrl+Z takes back the line and nothing else. The caret and
    /// the selection stay where they were.
    fn capture_in_tab(
        &mut self,
        index: usize,
        time: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(tab) = self.tabs.items_mut().get_mut(index) else {
            return Ok(());
        };
        if tab.missing || tab.read_only || tab.doc.in_conflict() {
            return Err("La nota de hoy tiene cambios sin resolver".into());
        }
        let (id, editor) = (tab.id.clone(), tab.editor.clone());
        let field = editor.read(cx);
        let (old, selection) = (field.text().to_string(), field.selection());
        let new = capture(&old, time, text);
        let edit = TypedEdit {
            range: old.len()..old.len(),
            text: new[old.len()..].to_string(),
            selection,
        };
        editor.update(cx, |field, cx| field.apply_edit(edit, cx));
        tab.doc.edited(&new);
        let saved = self.flush_tab(&id, cx);
        if saved.is_err() {
            // The field keeps the text: the note must not have it too.
            editor.update(cx, |field, cx| field.undo(cx));
            if let Some(tab) = self.tabs.items_mut().get_mut(index) {
                tab.doc.edited(&old);
            }
        }
        self.refresh_preview(cx);
        self.highlight(&editor, cx);
        saved
    }

    fn capture_task(&mut self, title: String, window: &mut Window, cx: &mut Context<Self>) {
        let vault = self.vault_dir.clone();
        let new = NewTask {
            title,
            ..NewTask::default()
        };
        let done = self.tasks.writers.run(&vault.join("Tareas"), move |store| {
            checked_dir(&vault, None).map_err(TaskError::Invalid)?;
            store.create(vec![new], &Actor::User, &now())
        });
        if let Some(open) = &mut self.capture {
            open.busy = true;
        }
        cx.spawn_in(window, async move |this, cx| {
            let result = match done.await {
                Ok(result) => result.map_err(|e| e.to_string()),
                Err(_) => Err("el hilo de escritura terminó".into()),
            };
            // A failed update means the window is gone.
            let _ = this.update_in(cx, |app, window, cx| match result {
                Ok(written) => {
                    app.take_written(&written);
                    app.relayout(cx);
                    app.index_written(written.iter().map(|t| t.path.clone()).collect(), cx);
                    app.captured("Tarea personal creada", window, cx);
                }
                Err(e) => app.capture_failed(format!("No se pudo crear la tarea: {e}"), cx),
            });
        })
        .detach();
    }
}
