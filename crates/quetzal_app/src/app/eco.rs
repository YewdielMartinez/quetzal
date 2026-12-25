//! The window's side of the ecosystem link ([`crate::eco`], [`crate::bridge`]): incoming
//! requests, "Enviar a Selachi" and the `dronte://` / `selachi://` links.

use std::sync::{Arc, Mutex, PoisonError};

use eco_link::{Incoming, LinkServer, Reply, Responder};
use gpui::{AppContext as _, Context, Window};
use mk_ui::toast::Toast;
use quetzal_vault::NoteKind;

use super::{PaletteKind, QuetzalApp};
use crate::bridge::Bridge;
use crate::eco::{self, answer, Action, Draft, Listening};
use crate::queue::SaveQueue;

/// Links and searches that may wait for the index; older ones give way.
const WAITING: usize = 16;

/// What `main` hands to the window.
pub struct LinkBoot {
    pub listening: Option<Listening>,
    pub bridge: Bridge,
    /// The `quetzal://` argument of a cold start.
    pub uri: Option<String>,
}

pub struct LinkState {
    /// Keeps this instance listening.
    _server: Option<LinkServer>,
    /// Links and searches received while the index was loading, already answered.
    waiting: Vec<Action>,
    /// Notes received meanwhile. Shared with the writer thread, which drops them once written.
    queue: Arc<Mutex<SaveQueue>>,
}

impl LinkState {
    pub(super) fn new(queue: SaveQueue) -> Self {
        Self {
            _server: None,
            waiting: Vec::new(),
            queue: Arc::new(Mutex::new(queue)),
        }
    }
}

fn locked(queue: &Mutex<SaveQueue>) -> std::sync::MutexGuard<'_, SaveQueue> {
    queue.lock().unwrap_or_else(PoisonError::into_inner)
}

impl QuetzalApp {
    pub(super) fn install_link(
        &mut self,
        listening: Option<Listening>,
        uri: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(listening) = listening {
            self.link._server = Some(listening.server);
            let requests = listening.requests;
            // Sleeps until a request arrives: no timer, no polling.
            cx.spawn_in(window, async move |this, cx| {
                while let Ok(Incoming { request, responder }) = requests.recv().await {
                    let alive =
                        this.update_in(cx, |app, window, cx| match eco::action_of(request) {
                            Ok(action) => app.receive(action, Some(responder), window, cx),
                            Err(e) => responder.reply(Reply::error(e)),
                        });
                    if alive.is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        if let Some(uri) = uri {
            match eco::action_of_uri(&uri) {
                Ok(action) => self.receive(action, None, window, cx),
                Err(e) => self.toast(Toast::error(e), cx),
            }
        }
    }

    pub(crate) fn receive(
        &mut self,
        action: Action,
        responder: Option<Responder>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.activate_window();
        cx.activate(true);
        if action == Action::Focus {
            return answer(responder, Reply::ok("ventana activada"));
        }
        if self.service.is_some() {
            return self.perform(action, responder, window, cx);
        }
        match action {
            Action::Save(draft) => match locked(&self.link.queue).push(draft) {
                Ok(()) => answer(responder, Reply::ok("en cola")),
                Err(e) => answer(responder, Reply::error(e)),
            },
            action => {
                answer(responder, Reply::ok("se abrirá al cargar la bóveda"));
                if self.link.waiting.len() == WAITING {
                    self.link.waiting.remove(0);
                }
                self.link.waiting.push(action);
            }
        }
    }

    /// Does what arrived while the index was loading, or was left by an earlier run. Deferred:
    /// opening needs the window.
    pub(super) fn replay_waiting(&mut self, cx: &mut Context<Self>) {
        let window = self.window;
        cx.defer(move |cx| {
            // A failed update means the window is gone.
            let _ = window.update(cx, |app, window, cx| {
                let notes = locked(&app.link.queue).take();
                for (id, draft) in notes {
                    app.save_received(draft, None, Some(id), window, cx);
                }
                for action in std::mem::take(&mut app.link.waiting) {
                    app.perform(action, None, window, cx);
                }
            });
        });
    }

    pub(super) fn perform(
        &mut self,
        action: Action,
        responder: Option<Responder>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The request is about to change what is on screen.
        self.palette = None;
        self.dialog = None;
        match action {
            Action::Focus => answer(responder, Reply::ok("ventana activada")),
            Action::Search(query) => {
                self.settings_view = None;
                self.open_palette(PaletteKind::Search, window, cx);
                if let Some(palette) = &self.palette {
                    palette
                        .input
                        .update(cx, |field, cx| field.set_text(&query, cx));
                }
                self.refresh_palette(cx);
                answer(responder, Reply::ok("búsqueda abierta"));
            }
            Action::OpenNote { path, project } => {
                let found = self
                    .service
                    .as_ref()
                    .and_then(|s| eco::find_note(&s.read(), &path, project.as_deref()));
                match found {
                    Some(id) => {
                        self.open_note(&id, window, cx);
                        answer(responder, Reply::ok("nota abierta"));
                    }
                    None => {
                        let message = format!("No se encontró la nota «{path}»");
                        self.toast(Toast::error(message.clone()), cx);
                        answer(responder, Reply::error(message));
                    }
                }
            }
            Action::Save(draft) => self.save_received(draft, responder, None, window, cx),
            Action::OpenTask(id) => {
                let found = self.service.as_ref().and_then(|s| {
                    let vault = s.read();
                    let id = quetzal_vault::TaskId::parse(&id)?;
                    vault.task_by_id(&id).map(|n| n.id.clone())
                });
                self.open_target(found, "No se encontró esa tarea", responder, window, cx);
            }
            Action::OpenCanvas { path, project } => {
                let found = self.service.as_ref().and_then(|s| {
                    let vault = s.read();
                    let board = vault.board_in(&path, project.as_deref())?;
                    Some(board.path().to_path_buf())
                });
                match found {
                    Some(board) => {
                        self.open_canvas(board, window, cx);
                        answer(responder, Reply::ok("pizarra abierta"));
                    }
                    None => {
                        let message = format!("No se encontró la pizarra «{path}»");
                        self.toast(Toast::error(message.clone()), cx);
                        answer(responder, Reply::error(message));
                    }
                }
            }
            Action::OpenBoard { path, project } => {
                let found = self.service.as_ref().and_then(|s| {
                    let vault = s.read();
                    eco::find_note(&vault, &path, project.as_deref())
                        .filter(|id| vault.get(id).is_some_and(|n| n.kind == NoteKind::Board))
                });
                self.open_target(found, "No se encontró ese tablero", responder, window, cx);
            }
        }
    }

    fn open_target(
        &mut self,
        found: Option<quetzal_vault::NoteId>,
        missing: &str,
        responder: Option<Responder>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match found {
            Some(id) => {
                self.settings_view = None;
                self.open_note(&id, window, cx);
                answer(responder, Reply::ok("abierto"));
            }
            None => {
                self.toast(Toast::error(missing.to_string()), cx);
                answer(responder, Reply::error(missing));
            }
        }
    }

    /// The queued item `number` was written, or stays for the next try.
    pub(crate) fn queued_done(&mut self, number: Option<u64>, written: bool) {
        let Some(number) = number else {
            return;
        };
        let mut queue = locked(&self.link.queue);
        if written {
            queue.written(number);
        } else {
            queue.failed(number);
        }
    }

    /// Writes a received note; `queued` is its number when it was already acknowledged.
    fn save_received(
        &mut self,
        draft: Draft,
        responder: Option<Responder>,
        queued: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if draft.task.is_some() {
            return self.create_received_task(draft, responder, queued, window, cx);
        }
        let Some(service) = self.service.clone() else {
            return answer(responder, Reply::error("la bóveda no está abierta"));
        };
        let folder = self.settings.new_note_folder.clone();
        let queue = self.link.queue.clone();
        let unknown = eco::lacks_project(service.read().roots(), &draft);
        let projects = self.selachi_projects(unknown, cx);
        cx.spawn_in(window, async move |this, cx| {
            let projects = projects.await;
            // Queued before the note, so it finds its project mounted.
            let mounted = (!projects.is_empty()).then(|| service.mount(projects));
            let done = service.submit(move |vault| {
                let saved = eco::save_note(vault, &draft, &folder).and_then(|id| {
                    let note = vault.get(&id).ok_or("la nota desapareció")?;
                    Ok((eco::note_uri(note), note.title().to_string(), id))
                });
                // Here, so a note written while the window closes is not written twice.
                if let Some(number) = queued {
                    match &saved {
                        Ok(_) => locked(&queue).written(number),
                        Err(_) => locked(&queue).failed(number),
                    }
                }
                saved
            });
            let mounted = match mounted {
                Some(mounted) => mounted.await.ok(),
                None => None,
            };
            let result = done
                .await
                .unwrap_or_else(|_| Err("el hilo de escritura terminó".into()));
            let _ = this.update_in(cx, |app, window, cx| {
                if let Some((true, changes)) = mounted {
                    app.on_changes(&changes, cx);
                }
                match result {
                    Ok((uri, title, id)) => {
                        app.open_note(&id, window, cx);
                        app.after_write(cx);
                        app.toast(Toast::success(format!("Nota recibida: {title}")), cx);
                        answer(responder, Reply::ok(uri));
                    }
                    Err(e) => {
                        let kept = if queued.is_some() {
                            ". Sigue en cola para el próximo arranque"
                        } else {
                            ""
                        };
                        app.toast(
                            Toast::error(format!("No se pudo guardar la nota: {e}{kept}")),
                            cx,
                        );
                        answer(responder, Reply::error(e));
                    }
                }
            });
        })
        .detach();
    }

    pub fn toast(&mut self, toast: Toast, cx: &mut Context<Self>) {
        self.toaster.update(cx, |t, cx| {
            t.push(toast, cx);
        });
    }

    pub fn send_to_selachi(&mut self, cx: &mut Context<Self>) {
        if !self.settings.ecosystem.bridge_selachi {
            self.toast(
                Toast::warning("Ese puente está desactivado en Configuración"),
                cx,
            );
            return;
        }
        let Some(tab) = self.tabs.active() else {
            return;
        };
        let title = tab.title.clone();
        let body = tab.editor.read(cx).text().to_string();
        let bridge = self.bridge.clone();
        let work = cx.background_spawn(async move { bridge.send_to_composer(&title, &body) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |app, cx| {
                let toast = match result {
                    Ok(()) => Toast::success("Añadido al mensaje de Selachi, sin enviar"),
                    Err(e) => Toast::error(e.to_string()),
                };
                app.toast(toast, cx);
            });
        })
        .detach();
    }

    /// A `dronte://` or `selachi://` link, from the preview or the graph.
    pub(super) fn open_app_link(&mut self, uri: &str, cx: &mut Context<Self>) {
        let prefs = &self.settings.ecosystem;
        let scheme = uri.split(':').next().unwrap_or("").to_ascii_lowercase();
        let off = (scheme == "selachi" && !prefs.bridge_selachi)
            || (scheme == "dronte" && !prefs.bridge_dronte);
        if off {
            self.toast(
                Toast::warning("Ese puente está desactivado en Configuración"),
                cx,
            );
            return;
        }
        let (bridge, uri) = (self.bridge.clone(), uri.to_string());
        let work = cx.background_spawn(async move { bridge.open_uri(&uri) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |app, cx| match result {
                Ok(false) => {}
                Ok(true) => app.toast(Toast::info("Abriendo la aplicación…"), cx),
                Err(e) => app.toast(Toast::error(e.to_string()), cx),
            });
        })
        .detach();
    }
}
