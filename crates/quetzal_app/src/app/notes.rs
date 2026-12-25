//! Open notes: tabs, autosave and what happens to them when the disk changes.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::channel::oneshot;
use gpui::{AppContext as _, Context, Entity, Subscription, Task, Window};
use mk_ui::{EnterMode, TextField, TextFieldEvent};
use quetzal_vault::{ChangeSet, NoteId, Vault};

use super::typing::typed_hook;
use super::QuetzalApp;
use crate::document::{Document, External};
use crate::markdown::{self, Block};
use crate::service::VaultService;
use crate::settings::View;

pub struct Tab {
    pub id: NoteId,
    pub path: PathBuf,
    pub title: String,
    pub root: usize,
    pub rel_path: String,
    pub read_only: bool,
    pub doc: Document,
    pub editor: Entity<TextField>,
    /// Parsed preview of the editor text.
    pub blocks: Arc<Vec<Block>>,
    /// The file was removed while there were unsaved changes.
    pub missing: bool,
    /// Writes sent and not yet confirmed.
    saving: usize,
    save_task: Option<Task<()>>,
    _subscription: Subscription,
}

impl QuetzalApp {
    /// Opens a note: a task or a board in its view, anything else in a tab.
    pub fn open_note(&mut self, id: &NoteId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.open_as_task_view(id, window, cx) {
            self.open_note_tab(id, window, cx);
        }
    }

    /// Opens a note's text in a tab, or selects its tab.
    pub fn open_note_tab(&mut self, id: &NoteId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.close_tasks(window, cx) {
            return;
        }
        self.save_active(cx);
        match self.tabs.items().iter().position(|t| &t.id == id) {
            Some(index) => self.tabs.activate(index),
            None => {
                let Some(tab) = self.make_tab(id, cx) else {
                    self.notify_user("Esa nota ya no existe", cx);
                    return;
                };
                self.tabs.push(tab);
            }
        }
        self.graph_open = false;
        self.plans_open = false;
        self.leave_canvases(cx);
        self.graph.update(cx, |g, _| g.release());
        self.settings_view = None;
        self.activated(cx);
        self.focus_editor(window, cx);
    }

    fn activated(&mut self, cx: &mut Context<Self>) {
        if self.tabs.active().is_some() {
            self.journal.blank = None;
        }
        self.journal.calendar = None;
        self.selection.clear();
        self.planning.sheet = false;
        self.close_completion(cx);
        self.preview_scroll
            .set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
        self.editor_scroll
            .set_offset(gpui::point(gpui::px(0.0), gpui::px(0.0)));
        self.last_caret = None;
        self.refresh_preview(cx);
        self.refresh_context(cx);
        self.persist();
        cx.notify();
    }

    fn make_tab(&mut self, id: &NoteId, cx: &mut Context<Self>) -> Option<Tab> {
        let service = self.service.clone()?;
        let vault = service.read();
        let note = vault.get(id)?;
        let read_only = vault.roots().get(note.root).is_none_or(|r| r.read_only);
        let doc = Document::new(note.body());
        let (editor, subscription) = self.make_editor(&doc.editor_text(), 0, read_only, cx);
        Some(Tab {
            id: id.clone(),
            path: note.path().to_path_buf(),
            title: note.title().to_string(),
            root: note.root,
            rel_path: note.rel_path.clone(),
            read_only,
            doc,
            editor,
            blocks: Arc::default(),
            missing: false,
            saving: 0,
            save_task: None,
            _subscription: subscription,
        })
    }

    fn make_editor(
        &self,
        text: &str,
        caret: usize,
        read_only: bool,
        cx: &mut Context<Self>,
    ) -> (Entity<TextField>, Subscription) {
        let editor = self.build_editor(
            text,
            caret,
            read_only,
            "Escribe en Markdown; [[enlaza]] otras notas",
            cx,
        );
        let subscription = cx.subscribe(&editor, |app, editor, event, cx| match event {
            TextFieldEvent::Changed => app.on_edit(&editor, cx),
            TextFieldEvent::Blur => {
                app.close_completion(cx);
                app.save_editor(&editor, cx);
            }
            _ => {}
        });
        (editor, subscription)
    }

    /// A Markdown editor with the writing helps; the caller listens to what it changes.
    pub(crate) fn build_editor(
        &self,
        text: &str,
        caret: usize,
        read_only: bool,
        placeholder: &'static str,
        cx: &mut Context<Self>,
    ) -> Entity<TextField> {
        let theme = self.editor_theme();
        let prefs = &self.settings.editor;
        let (size, line) = (prefs.font_size as f32, prefs.line_px());
        let app = cx.weak_entity();
        let typed = app.clone();
        let editor = cx.new(|cx| {
            TextField::area(theme, cx)
                .enter_mode(EnterMode::Newline)
                .monospace(true)
                .font_size(size)
                .line_height(line)
                .bare()
                .read_only(read_only)
                .placeholder(placeholder)
                .with_text(text)
                .on_key_intercept(move |event, _, window, cx| {
                    app.update(cx, |app, cx| {
                        app.completion_key(&event.keystroke, window, cx)
                            || app.typing_key(&event.keystroke, window, cx)
                    })
                    .unwrap_or(false)
                })
                .on_typed(move |text, selection, typed_text, cx| {
                    typed_hook(&typed, text, selection, typed_text, cx)
                })
        });
        editor.update(cx, |field, cx| field.set_caret(caret, cx));
        self.highlight(&editor, cx);
        // Caret moves only notify; the observation ends with the editor.
        cx.observe(&editor, |app, editor, cx| {
            app.caret_moved(&editor, cx);
            app.selection_changed(&editor, cx);
        })
        .detach();
        editor
    }

    /// The font travels in the theme, so the fields keep their undo history.
    pub(super) fn retheme_editors(&mut self, cx: &mut Context<Self>) {
        let theme = self.editor_theme();
        for tab in self.tabs.items_mut() {
            tab.editor
                .update(cx, |field, cx| field.set_theme(theme, cx));
        }
        self.highlight_all(cx);
    }

    /// Size and line height are fixed when a field is built (mk_ui has no setter), so this keeps
    /// text and selection but undo history starts over.
    pub(super) fn rebuild_editors(&mut self, cx: &mut Context<Self>) {
        for index in 0..self.tabs.items().len() {
            self.save_tab(index, cx);
            let tab = &self.tabs.items()[index];
            let field = tab.editor.read(cx);
            let (text, selection) = (field.text().to_string(), field.selection());
            let (editor, subscription) = self.make_editor(&text, 0, tab.read_only, cx);
            editor.update(cx, |field, cx| field.set_selection(selection, cx));
            let tab = &mut self.tabs.items_mut()[index];
            tab.editor = editor;
            tab._subscription = subscription;
            // A pending autosave names the old field.
            tab.save_task = None;
        }
        self.last_caret = None;
    }

    pub(super) fn restore_tabs(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let find = |vault: &Vault, path: &PathBuf| {
            vault
                .notes()
                .find(|n| n.path() == path.as_path())
                .map(|n| n.id.clone())
        };
        let (ids, active) = {
            let vault = service.read();
            let ids: Vec<NoteId> = self
                .settings
                .open_tabs
                .iter()
                .filter_map(|p| find(&vault, p))
                .collect();
            let active = self
                .settings
                .active_tab
                .as_ref()
                .and_then(|p| find(&vault, p));
            (ids, active)
        };
        // Notes opened while the index loaded stay.
        for id in ids {
            if !self.tabs.items().iter().any(|t| t.id == id) {
                if let Some(tab) = self.make_tab(&id, cx) {
                    self.tabs.push(tab);
                }
            }
        }
        if let Some(index) = self
            .tabs
            .items()
            .iter()
            .position(|t| Some(&t.id) == active.as_ref())
        {
            self.tabs.activate(index);
        }
        self.restored = true;
        self.activated(cx);
        self.open_today_at_start(cx);
    }

    pub fn activate_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.close_tasks(window, cx) {
            return;
        }
        self.save_active(cx);
        self.tabs.activate(index);
        self.graph_open = false;
        self.plans_open = false;
        self.leave_canvases(cx);
        self.graph.update(cx, |g, _| g.release());
        self.settings_view = None;
        self.activated(cx);
        self.focus_editor(window, cx);
    }

    pub fn cycle_tab(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.close_tasks(window, cx) {
            return;
        }
        self.save_active(cx);
        self.tabs.cycle(back);
        self.plans_open = false;
        self.leave_canvases(cx);
        self.activated(cx);
        self.focus_editor(window, cx);
    }

    pub fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(e) = self.save_tab_now(index, cx) {
            self.notify_user(format!("{e}. La pestaña sigue abierta"), cx);
            return;
        }
        if let Some(tab) = self.tabs.items_mut().get_mut(index) {
            // Closing must not drop text that could not go to its own file.
            if tab.doc.dirty && (tab.missing || tab.doc.in_conflict()) {
                self.notify_user("Resuelve los cambios sin guardar antes de cerrar", cx);
                return;
            }
        }
        self.tabs.close(index);
        self.activated(cx);
        self.focus_editor(window, cx);
    }

    fn tab_of(&self, editor: &Entity<TextField>) -> Option<usize> {
        self.tabs.items().iter().position(|t| &t.editor == editor)
    }

    fn on_edit(&mut self, editor: &Entity<TextField>, cx: &mut Context<Self>) {
        let Some(index) = self.tab_of(editor) else {
            return;
        };
        let text = editor.read(cx).text().to_string();
        let Some(tab) = self.tabs.items_mut().get_mut(index) else {
            return;
        };
        tab.doc.edited(&text);
        let pause = Duration::from_millis(u64::from(self.settings.editor.autosave_ms));
        // Replacing the task restarts the pause; without changes no timer exists.
        tab.save_task = tab.doc.dirty.then(|| {
            let editor = editor.clone();
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(pause).await;
                let _ = this.update(cx, |app, cx| app.save_editor(&editor, cx));
            })
        });
        if self.view == View::Split {
            self.refresh_preview(cx);
        }
        self.highlight(editor, cx);
        self.edited_table(editor, cx);
        self.refresh_completion(editor, true, cx);
        cx.notify();
    }

    fn save_editor(&mut self, editor: &Entity<TextField>, cx: &mut Context<Self>) {
        if let Some(index) = self.tab_of(editor) {
            self.save_tab(index, cx);
        }
    }

    pub fn save_active(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.tabs.active_index() {
            self.save_tab(index, cx);
        }
    }

    pub(super) fn save_tab(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let Some(tab) = self.tabs.items_mut().get_mut(index) else {
            return;
        };
        if tab.missing || tab.read_only {
            return;
        }
        let text = tab.editor.read(cx).text().to_string();
        let Some((previous, next)) = tab.doc.begin_save(&text) else {
            return;
        };
        tab.saving += 1;
        let id = tab.id.clone();
        let done = service.submit({
            let id = id.clone();
            move |vault| vault.save(&id, &next).map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = done.await;
            let _ = this.update(cx, |app, cx| {
                let error = match result {
                    Ok(Ok(())) => None,
                    Ok(Err(e)) => Some(e),
                    Err(_) => Some("el hilo de escritura terminó".to_string()),
                };
                if let Some(tab) = app.tabs.items_mut().iter_mut().find(|t| t.id == id) {
                    tab.saving = tab.saving.saturating_sub(1);
                    if error.is_some() {
                        tab.doc.save_failed(previous);
                    }
                }
                match error {
                    Some(e) => app.notify_user(format!("No se pudo guardar: {e}"), cx),
                    None => app.refresh_context(cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// [`QuetzalApp::save_tab`], waiting for the write: for when the tab is about to go.
    fn save_tab_now(&mut self, index: usize, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(service) = self.service.clone() else {
            return Ok(());
        };
        let Some(tab) = self.tabs.items_mut().get_mut(index) else {
            return Ok(());
        };
        if tab.missing || tab.read_only {
            return Ok(());
        }
        let text = tab.editor.read(cx).text().to_string();
        let id = tab.id.clone();
        tab.doc
            .flush(&text, tab.saving > 0, |next| {
                wait(service.submit(move |vault| vault.save(&id, &next).map_err(|e| e.to_string())))
            })
            .map_err(|e| format!("No se pudo guardar «{}»: {e}", tab.title))
    }

    /// Writes everything unsaved and waits for it, for closing the window and remounting.
    /// `false` when some text could not be written: it stays in its tab.
    pub fn flush_all(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.flush_detail(cx) {
            return false;
        }
        if !self.canvas.view.update(cx, |view, cx| view.flush(cx)) {
            return false;
        }
        let Some(service) = self.service.clone() else {
            return true;
        };
        let mut failure = None;
        for index in 0..self.tabs.items().len() {
            if let Err(e) = self.save_tab_now(index, cx) {
                failure = Some(e);
            }
            // Text that cannot go to its own file is kept next to it.
            let tab = &mut self.tabs.items_mut()[index];
            if tab.doc.dirty && (tab.missing || tab.doc.in_conflict()) {
                let body = tab.editor.read(cx).text().to_string();
                match keep_copy(&service, tab.root, &tab.rel_path, body) {
                    Ok(()) => tab.doc.dirty = false,
                    Err(e) => {
                        failure = Some(format!("No se pudo guardar «{}»: {e}", tab.title));
                    }
                }
            }
        }
        // Jobs run in order, so this returns once every write before it is done.
        let _ = futures::executor::block_on(service.submit(|_| ()));
        match failure {
            Some(e) => {
                self.notify_user(e, cx);
                false
            }
            None => true,
        }
    }

    /// Compares every open note with the index.
    pub(super) fn sync_tabs(&mut self, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let vault = service.read();
        for tab in self.tabs.items_mut() {
            // A queued write makes the index look older than the tab.
            if tab.saving > 0 {
                continue;
            }
            let Some(note) = vault.get(&tab.id) else {
                continue;
            };
            tab.missing = false;
            tab.title = note.title().to_string();
            compare(tab, note.body(), cx);
        }
        drop(vault);
        // A reload replaces the text without an edit, which drops the styles.
        self.highlight_all(cx);
        self.refresh_preview(cx);
    }

    /// Reads `paths` again before writing over them: a change the watcher has not told yet
    /// becomes a reload or a conflict instead of being overwritten.
    pub(super) fn refresh_from_disk(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let changes = service.submit({
            let paths = paths.clone();
            move |vault| vault.apply_changes(&paths)
        });
        if let Ok(changes) = futures::executor::block_on(changes) {
            if !changes.is_empty() {
                self.on_changes(&changes, cx);
            }
        }
        let ids: Vec<NoteId> = self
            .tabs
            .items()
            .iter()
            .filter(|t| paths.contains(&t.path))
            .map(|t| t.id.clone())
            .collect();
        for id in ids {
            self.adopt_disk(&id, cx);
        }
    }

    /// Compares the tab of `id` with the index, even while a write of it is unconfirmed: only
    /// for a caller that has just waited for every write.
    pub(super) fn adopt_disk(&mut self, id: &NoteId, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let vault = service.read();
        if let (Some(note), Some(tab)) = (
            vault.get(id),
            self.tabs.items_mut().iter_mut().find(|t| &t.id == id),
        ) {
            compare(tab, note.body(), cx);
        }
        drop(vault);
        self.highlight_all(cx);
        self.refresh_preview(cx);
    }

    /// Writes what the tab of `id` has unsaved and waits for it.
    pub(super) fn flush_tab(&mut self, id: &NoteId, cx: &mut Context<Self>) -> Result<(), String> {
        match self.tabs.items().iter().position(|t| &t.id == id) {
            Some(index) => self.save_tab_now(index, cx),
            None => Ok(()),
        }
    }

    pub(super) fn apply_to_tabs(&mut self, changes: &ChangeSet, cx: &mut Context<Self>) {
        let mut index = 0;
        let mut closed = false;
        while index < self.tabs.items().len() {
            let tab = &mut self.tabs.items_mut()[index];
            if changes.removed.contains(&tab.id) {
                // An unconfirmed write may be about to fail: that text is unsaved too.
                if tab.doc.dirty || tab.saving > 0 {
                    tab.doc.dirty = true;
                    tab.missing = true;
                    tab.save_task = None;
                } else {
                    self.tabs.close(index);
                    closed = true;
                    continue;
                }
            }
            index += 1;
        }
        self.sync_tabs(cx);
        if closed {
            self.persist();
        }
        cx.notify();
    }

    /// Settles a conflict: `mine` overwrites the disk, otherwise the disk text is shown.
    pub fn resolve_conflict(&mut self, mine: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.active_mut() else {
            return;
        };
        if mine {
            tab.doc.keep_mine();
            self.save_active(cx);
        } else if let Some(text) = tab.doc.take_disk() {
            tab.editor.update(cx, |field, cx| field.set_text(&text, cx));
            self.highlight_all(cx);
            self.refresh_preview(cx);
        }
        cx.notify();
    }

    /// For a removed note with unsaved text: writes it again or throws it away.
    pub fn resolve_missing(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(index), Some(service)) = (self.tabs.active_index(), self.service.clone()) else {
            return;
        };
        let Some(tab) = self.tabs.items().get(index) else {
            return;
        };
        let mut written = None;
        if keep {
            let body = tab.editor.read(cx).text().to_string();
            let (root, rel) = (tab.root, tab.rel_path.clone());
            let done = service.submit(move |vault| {
                vault
                    .create_note(root, &rel, "", &[], &body)
                    .map_err(|e| e.to_string())
            });
            // The tab only goes once its text is on disk.
            match wait(done) {
                Ok(id) => written = Some(id),
                Err(e) => return self.notify_user(format!("No se pudo guardar: {e}"), cx),
            }
        }
        self.tabs.close(index);
        self.activated(cx);
        self.focus_editor(window, cx);
        if let Some(id) = written {
            self.open_note(&id, window, cx);
            self.after_write(cx);
        }
    }

    /// Parses the active note again if the preview is showing.
    pub(super) fn refresh_preview(&mut self, cx: &mut Context<Self>) {
        if self.view == View::Edit {
            return;
        }
        let Some(tab) = self.tabs.active_mut() else {
            return;
        };
        tab.blocks = Arc::new(markdown::parse(tab.editor.read(cx).text()));
    }
}

/// The file has `body` now: a tab without changes shows it, one with changes is in conflict.
fn compare(tab: &mut Tab, body: &str, cx: &mut Context<QuetzalApp>) {
    let text = tab.editor.read(cx).text().to_string();
    if let External::Reload(disk) = tab.doc.external(body, &text) {
        tab.editor.update(cx, |field, cx| field.set_text(&disk, cx));
        tab.save_task = None;
    }
}

fn wait<T>(done: oneshot::Receiver<Result<T, String>>) -> Result<T, String> {
    futures::executor::block_on(done).unwrap_or_else(|_| Err("el hilo de escritura terminó".into()))
}

fn keep_copy(service: &VaultService, root: usize, rel: &str, body: String) -> Result<(), String> {
    let stem = rel.rsplit_once('.').map_or(rel, |(stem, _)| stem);
    let copy = format!("{stem} (sin guardar)");
    wait(service.submit(move |vault| {
        let mut failure = String::new();
        for n in 1..100 {
            let name = if n == 1 {
                copy.clone()
            } else {
                format!("{copy} {n}")
            };
            match vault.create_note(root, &name, "", &[], &body) {
                Ok(_) => return Ok(()),
                Err(e) => failure = e.to_string(),
            }
        }
        Err(failure)
    }))
}
