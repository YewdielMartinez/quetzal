//! Creating, renaming and deleting notes, and following links.

use eco_canvas::ElementId;
use std::path::PathBuf;

use futures::channel::oneshot;
use gpui::{Context, Entity, Focusable as _, Subscription, Window};
use mk_ui::toast::Toast;
use mk_ui::{TextField, TextFieldEvent};
use quetzal_vault::{DocumentRewrite, NoteId};

use super::QuetzalApp;
use crate::settings::View;
use crate::templates::{self, Template};

pub enum Dialog {
    NewNote {
        root: usize,
        folder: String,
        field: Entity<TextField>,
        templates: Vec<Template>,
        /// Index into `templates`; `None` is an empty note.
        template: Option<usize>,
        _subscription: Subscription,
    },
    Rename {
        id: NoteId,
        field: Entity<TextField>,
        _subscription: Subscription,
    },
    Delete {
        id: NoteId,
        title: String,
    },
    NewCanvas {
        place: String,
        folder: PathBuf,
        field: Entity<TextField>,
        _subscription: Subscription,
    },
    RenameCanvas {
        path: PathBuf,
        field: Entity<TextField>,
        _subscription: Subscription,
    },
    DeleteCanvas {
        path: PathBuf,
    },
    /// "Agregar enlace" for an element of the board.
    CanvasLink {
        id: ElementId,
        field: Entity<TextField>,
        _subscription: Subscription,
    },
    /// What "Importar" did.
    ImportReport(Vec<String>),
    /// "Exportar" the open board.
    Export(Box<super::Export>),
    /// "Pasar lo pendiente a hoy".
    Carry(Box<super::CarryOver>),
    /// "Resumen de versión".
    Release(Box<super::Release>),
    /// Repository documents still use the old name of a renamed note. Their files are only
    /// written if the user asks.
    Documents {
        pending: DocumentRewrite,
        /// Where each one is.
        names: Vec<String>,
    },
}

/// The file a link to a missing note should create: no heading or block part.
pub fn link_file(target: &str) -> Option<String> {
    let name = target.split(['#', '^', '|']).next()?.trim();
    (!name.is_empty()).then(|| name.replace('\\', "/"))
}

impl QuetzalApp {
    /// The folder new notes go to: the active note's root if writable, else the vault.
    fn default_root(&self) -> usize {
        // A new note never lands in a repository unless it is asked for there.
        let docs = |root: usize| {
            self.service
                .as_ref()
                .is_some_and(|s| s.read().roots().get(root).is_some_and(|r| r.is_docs()))
        };
        self.tabs
            .active()
            .filter(|t| !t.read_only && !docs(t.root))
            .map_or(0, |t| t.root)
    }

    /// Where a new note with no chosen folder goes.
    fn new_note_place(&self) -> (usize, String) {
        let folder = &self.settings.new_note_folder;
        if folder.is_empty() {
            (self.default_root(), String::new())
        } else {
            (0, folder.clone())
        }
    }

    pub(super) fn name_field(
        &mut self,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<TextField>, Subscription) {
        let field = self.new_field("Nombre de la nota", cx);
        field.update(cx, |f, cx| {
            f.set_text(value, cx);
            f.select_all(cx);
        });
        let subscription =
            cx.subscribe_in(&field, window, |app, _, event, window, cx| match event {
                TextFieldEvent::Submit => app.confirm_dialog(window, cx),
                TextFieldEvent::Cancel => app.close_dialog(window, cx),
                _ => {}
            });
        window.focus(&field.focus_handle(cx));
        self.typing.focus_dialog = true;
        (field, subscription)
    }

    pub fn ask_new_note(
        &mut self,
        at: Option<(usize, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (root, folder) = at.unwrap_or_else(|| self.new_note_place());
        let (field, subscription) = self.name_field("", window, cx);
        self.dialog = Some(Dialog::NewNote {
            root,
            folder,
            field,
            templates: templates::all(&self.vault_dir),
            template: None,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// Picks what the new note starts with.
    pub fn choose_template(&mut self, choice: Option<usize>, cx: &mut Context<Self>) {
        if let Some(Dialog::NewNote { template, .. }) = &mut self.dialog {
            *template = choice;
            cx.notify();
        }
    }

    pub fn ask_rename(&mut self, id: NoteId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(title) = self.writable_title(&id, cx) else {
            return;
        };
        let (field, subscription) = self.name_field(&title, window, cx);
        self.dialog = Some(Dialog::Rename {
            id,
            field,
            _subscription: subscription,
        });
        cx.notify();
    }

    pub fn ask_delete(&mut self, id: NoteId, cx: &mut Context<Self>) {
        if let Some(title) = self.writable_title(&id, cx) {
            self.dialog = Some(Dialog::Delete { id, title });
            cx.notify();
        }
    }

    fn writable_title(&mut self, id: &NoteId, cx: &mut Context<Self>) -> Option<String> {
        let service = self.service.clone()?;
        let vault = service.read();
        let note = vault.get(id)?;
        if vault.roots().get(note.root).is_none_or(|r| r.read_only) {
            drop(vault);
            self.notify_user("Esa carpeta es de solo lectura", cx);
            return None;
        }
        Some(note.title().to_string())
    }

    pub fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(dialog) = self.dialog.take() {
            if let Dialog::Export(state) = dialog {
                if let Some(preview) = state.preview {
                    // Not in the atlas if it was never painted.
                    let _ = window.drop_image(preview);
                }
            }
            self.focus_editor(window, cx);
            cx.notify();
        }
    }

    pub fn confirm_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        match dialog {
            Dialog::NewNote {
                root,
                folder,
                field,
                mut templates,
                template,
                ..
            } => {
                let name = field.read(cx).text().trim().to_string();
                if !name.is_empty() {
                    let rel = if folder.is_empty() {
                        name
                    } else {
                        format!("{folder}/{name}")
                    };
                    match template.filter(|&i| i < templates.len()) {
                        Some(i) => {
                            let chosen = templates.swap_remove(i);
                            self.create_from_template(root, rel, &chosen, window, cx);
                        }
                        None => self.create_note(root, rel, window, cx),
                    }
                }
            }
            Dialog::Rename { id, field, .. } => {
                let title = field.read(cx).text().trim().to_string();
                if !title.is_empty() {
                    self.rename_note(id, title, cx);
                }
            }
            Dialog::Delete { id, .. } => self.delete_note(id, window, cx),
            Dialog::NewCanvas { folder, field, .. } => {
                let name = field.read(cx).text().trim().to_string();
                if !name.is_empty() {
                    self.create_canvas(folder, name, window, cx);
                }
            }
            Dialog::RenameCanvas { path, field, .. } => {
                let name = field.read(cx).text().trim().to_string();
                if !name.is_empty() {
                    self.rename_canvas(path, name, cx);
                }
            }
            Dialog::DeleteCanvas { path } => self.delete_canvas(path, cx),
            Dialog::Export(state) => self.export_board(*state, cx),
            // Both keep the window as they leave it.
            Dialog::Carry(state) => {
                self.carry_over(*state, window, cx);
                if self.dialog.is_some() {
                    return;
                }
            }
            Dialog::Release(state) => return self.make_release(state, window, cx),
            Dialog::CanvasLink {
                id,
                field,
                _subscription,
            } => {
                let url = field.read(cx).text().trim().to_string();
                if !url.is_empty() && !self.add_link(id.clone(), &url, cx) {
                    self.dialog = Some(Dialog::CanvasLink {
                        id,
                        field,
                        _subscription,
                    });
                    return;
                }
            }
            // The main button and Enter leave the repository as it is.
            Dialog::Documents { .. } | Dialog::ImportReport(_) => {}
        }
        self.focus_editor(window, cx);
        cx.notify();
    }

    pub fn create_note(
        &mut self,
        root: usize,
        rel: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let done = service.submit(move |vault| {
            vault
                .create_note(root, &rel, "", &[], "")
                .map_err(|e| e.to_string())
        });
        // A new note is for writing.
        if self.view == View::Preview {
            self.view = View::Edit;
        }
        self.open_when_done(done, window, cx);
    }

    pub(super) fn open_when_done(
        &mut self,
        done: oneshot::Receiver<Result<NoteId, String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let Ok(result) = done.await else {
                return;
            };
            let _ = this.update_in(cx, |app, window, cx| match result {
                Ok(id) => {
                    app.open_note(&id, window, cx);
                    app.after_write(cx);
                }
                Err(e) => app.notify_user(format!("No se pudo crear la nota: {e}"), cx),
            });
        })
        .detach();
    }

    /// "Actualizar documentos" of the dialog after a rename.
    pub fn rewrite_documents(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Documents { pending, .. }) = self.dialog.take() else {
            return;
        };
        self.focus_editor(window, cx);
        cx.notify();
        let Some(service) = self.service.clone() else {
            return;
        };
        // Unsaved text of those documents goes first.
        for index in 0..self.tabs.items().len() {
            self.save_tab(index, cx);
        }
        let done = service.submit(move |vault| {
            let outcome = vault.rewrite_documents(&pending);
            (outcome.updated.len(), outcome.failed.len())
        });
        cx.spawn(async move |this, cx| {
            let Ok((updated, failed)) = done.await else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                if failed > 0 {
                    app.notify_user(
                        format!("Se actualizaron {updated} documentos y {failed} no se pudieron"),
                        cx,
                    );
                }
                app.after_write(cx);
            });
        })
        .detach();
    }

    pub(crate) fn rename_note(&mut self, id: NoteId, title: String, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        // Links are rewritten on disk, so unsaved text must be there first. A board whose file
        // changed under it is not written: it is updated in memory.
        for index in 0..self.tabs.items().len() {
            self.save_tab(index, cx);
        }
        let board = self.canvas.view.update(cx, |view, cx| {
            let path = view.path()?.to_path_buf();
            (view.in_conflict() || view.flush(cx)).then_some(path)
        });
        let done = service.submit({
            let id = id.clone();
            move |vault| {
                // What was just saved may not have been seen by the watcher yet.
                if let Some(board) = &board {
                    vault.apply_changes(std::slice::from_ref(board));
                }
                let renamed = vault.rename(&id, &title).map_err(|e| e.to_string())?;
                let note = vault.get(&renamed.id).ok_or("la nota desapareció")?;
                let moved = (note.path().to_path_buf(), note.rel_path.clone());
                let documents: Vec<String> = renamed
                    .documents
                    .iter()
                    .flat_map(|d| &d.documents)
                    .filter_map(|id| {
                        let note = vault.get(id)?;
                        let root = vault.roots().get(note.root)?;
                        Some(format!("{} · {}", crate::roots::label(root), note.rel_path))
                    })
                    .collect();
                Ok::<_, String>((renamed, moved, documents))
            }
        });
        cx.spawn(async move |this, cx| {
            let Ok(result) = done.await else {
                return;
            };
            let _ = this.update(cx, |app, cx| match result {
                Ok((renamed, (path, rel), names)) => {
                    if let Some(tab) = app.tabs.items_mut().iter_mut().find(|t| t.id == id) {
                        tab.id = renamed.id;
                        tab.path = path;
                        tab.rel_path = rel;
                    }
                    let skipped = renamed.boards.as_ref().map_or(0, |b| b.skipped.len());
                    let left = renamed.skipped_read_only.len() + renamed.failed.len() + skipped;
                    if let Some(rewrite) = renamed.boards {
                        app.rewrite_boards(rewrite, cx);
                    }
                    if left > 0 {
                        app.notify_user(
                            format!("Renombrada; {left} notas conservan el enlace antiguo"),
                            cx,
                        );
                    }
                    if let Some(pending) = renamed.documents {
                        app.dialog = Some(Dialog::Documents { pending, names });
                    }
                    app.after_write(cx);
                    app.persist();
                }
                Err(e) => {
                    // An open task shows its old title again.
                    app.refresh_detail(cx);
                    app.notify_user(format!("No se pudo renombrar: {e}"), cx);
                }
            });
        })
        .detach();
    }

    fn delete_note(&mut self, id: NoteId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        if let Some(index) = self.tabs.items().iter().position(|t| t.id == id) {
            // Dropping the tab first cancels its autosave.
            self.tabs.close(index);
            self.refresh_preview(cx);
            self.persist();
            self.focus_editor(window, cx);
        }
        let done = service.submit(move |vault| vault.delete(&id).map_err(|e| e.to_string()));
        cx.spawn(async move |this, cx| {
            let Ok(result) = done.await else {
                return;
            };
            let _ = this.update(cx, |app, cx| match result {
                Ok(()) => app.after_write(cx),
                Err(e) => app.notify_user(format!("No se pudo eliminar: {e}"), cx),
            });
        })
        .detach();
    }

    /// A link clicked in the preview.
    pub fn follow_link(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(target) = url.strip_prefix("note:") {
            self.follow_note(target, window, cx);
        } else if let Some(uri) = url.strip_prefix("app:") {
            if uri
                .get(..10)
                .is_some_and(|s| s.eq_ignore_ascii_case("quetzal://"))
            {
                let from = self.tabs.active().map(|t| t.root);
                self.open_own_link(uri, from, window, cx);
            } else {
                self.open_app_link(uri, cx);
            }
        } else if let Some(web) = url.strip_prefix("web:") {
            cx.open_url(web);
        }
    }

    /// Opens the note a `[[link]]` names, creating it when there is none.
    fn follow_note(&mut self, target: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let from = self.tabs.active().map(|t| t.id.clone());
        let (found, board) = {
            let vault = service.read();
            let found = match &from {
                Some(from) => vault.resolve_link_from(target, from),
                None => vault.resolve_link(target),
            };
            let root = from.as_ref().and_then(|id| vault.get(id)).map(|n| n.root);
            let board = found
                .is_none()
                .then(|| vault.resolve_board(target, root))
                .flatten()
                .map(|b| b.path().to_path_buf());
            (found, board)
        };
        if let Some(board) = board {
            self.open_canvas(board, window, cx);
            return;
        }
        // A board that is not there is not made into a note.
        let name = target.split(['|', '#']).next().unwrap_or_default().trim();
        if found.is_none() && name.to_lowercase().ends_with(".excalidraw") {
            self.toast(Toast::warning("No encontrado"), cx);
            return;
        }
        match (found, link_file(target)) {
            (Some(id), _) => self.open_note(&id, window, cx),
            (None, Some(file)) => {
                let (root, folder) = self.new_note_place();
                // A link with its own path keeps it.
                if folder.is_empty() || file.contains('/') {
                    self.create_note(self.default_root(), file, window, cx);
                } else {
                    self.create_note(root, format!("{folder}/{file}"), window, cx);
                }
            }
            (None, None) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::link_file;

    #[test]
    fn missing_link_targets_become_file_names() {
        assert_eq!(link_file("Idea#Parte"), Some("Idea".into()));
        assert_eq!(link_file(" dir\\Nota "), Some("dir/Nota".into()));
        assert_eq!(link_file("#solo-encabezado"), None);
    }
}
