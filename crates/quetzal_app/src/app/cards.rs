//! The window's side of the live cards and the links of a board (`canvas::live` asks for them):
//! reading what the cards show, inserting one, opening what a link leads to and keeping the links
//! after a rename.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use eco_canvas::{Command, ElementId, Point};
use gpui::{AppContext as _, Context, Window};
use mk_ui::toast::Toast;
use quetzal_vault::{BoardOutcome, BoardRewrite, LinkTarget, NoteId, NoteKind};

use super::{Dialog, PaletteKind, QuetzalApp};
use crate::canvas::link::{self, NewCard};
use crate::canvas::{store, CanvasEvent};
use crate::eco;
use crate::service;
use crate::tree::FileRef;

const BAD_LINK: &str = "Ese enlace no se puede abrir";
const IN_CONFLICT: &str = "La pizarra cambió en disco: elige primero qué versión conservar";

/// By its name; what it holds is checked when it is read.
fn is_picture(path: &Path) -> bool {
    path.extension().is_some_and(|x| {
        ["png", "jpg", "jpeg", "gif", "webp"]
            .iter()
            .any(|known| x.eq_ignore_ascii_case(known))
    })
}

impl QuetzalApp {
    pub(super) fn on_board_event(&mut self, event: &CanvasEvent, cx: &mut Context<Self>) {
        match event {
            CanvasEvent::Links => self.refresh_cards(cx),
            CanvasEvent::Convert => self.open_convert(cx),
            CanvasEvent::Open(url) => {
                let url = url.clone();
                self.with_window(cx, move |app, window, cx| {
                    app.open_board_link(&url, window, cx);
                });
            }
            CanvasEvent::PickCard(at) => {
                let at = *at;
                self.with_window(cx, move |app, window, cx| app.pick_card(at, window, cx));
            }
            CanvasEvent::EditLink(id) => {
                let id = id.clone();
                self.with_window(cx, move |app, window, cx| app.ask_link(id, window, cx));
            }
            CanvasEvent::Notice(_) | CanvasEvent::Pen(_) | CanvasEvent::Prefs(_) => {}
            CanvasEvent::Dropped(file, at) => {
                let (file, at) = (file.clone(), *at);
                self.with_window(cx, move |app, window, cx| {
                    app.drop_on_board(file, at, window, cx);
                });
            }
            CanvasEvent::Unconvert(done) => self.unconvert(done.clone(), cx),
            CanvasEvent::Reconvert(done) => self.reconvert(done.clone(), cx),
            CanvasEvent::Export => self.ask_export(cx),
            CanvasEvent::CopyImage => {
                self.with_window(cx, |app, window, cx| app.copy_board_image(window, cx));
            }
        }
    }

    /// The events of the board come without its window.
    fn with_window(
        &self,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let window = self.window_handle();
        cx.defer(move |cx| {
            // A failed update means the window is gone.
            let _ = window.update(cx, f);
        });
    }

    pub(crate) fn is_canvas(&self, path: &Path) -> bool {
        self.service
            .as_ref()
            .is_some_and(|s| s.read().board_at(path).is_some())
    }

    /// The root of the open board, which its links are read from.
    fn board_root(&self, cx: &gpui::App) -> Option<usize> {
        let path = self.canvas.view.read(cx).path()?;
        let vault = self.service.as_ref()?.read();
        vault
            .board_at(path)
            .map(|b| b.root)
            .or_else(|| vault.root_of(path))
    }

    /// Reads what the cards of the board show, off the UI thread, only when the board or the
    /// index changed since the last time.
    pub(crate) fn refresh_cards(&mut self, cx: &mut Context<Self>) {
        self.refresh_side(cx);
        if !self.canvas.open || !self.canvas.editing {
            return;
        }
        let Some(service) = &self.service else {
            return;
        };
        let view = self.canvas.view.read(cx);
        let Some(path) = view.path().map(Path::to_path_buf) else {
            return;
        };
        let links = view.live_links();
        if links.is_empty() {
            return;
        }
        let shared = service.shared();
        let key = (path, service.read().revision(), links);
        let known = self.canvas.card_key.as_ref() == Some(&key);
        // A board just opened has nothing yet, whatever was read before.
        if known && key.2.iter().all(|l| view.has_card(l)) {
            return;
        }
        let (path, links) = (key.0.clone(), key.2.clone());
        if known && self.canvas.card_task.is_some() {
            return;
        }
        self.canvas.card_key = Some(key);
        let work = cx.background_spawn(async move {
            let vault = service::read(&shared);
            let root = vault
                .board_at(&path)
                .map(|b| b.root)
                .or_else(|| vault.root_of(&path));
            let cards = vault.cards(&links, root);
            links.into_iter().zip(cards).collect::<HashMap<_, _>>()
        });
        // Replacing the task drops a read that is already out of date.
        self.canvas.card_task = Some(cx.spawn(async move |this, cx| {
            let cards = work.await;
            // A failed update means the window is gone.
            let _ = this.update(cx, |app, cx| {
                app.canvas.card_task = None;
                app.canvas
                    .view
                    .update(cx, |view, cx| view.set_cards(cards, cx));
            });
        }));
    }

    /// Ctrl + click, a double click on a card or "Abrir enlace". Only web addresses, the links of
    /// the apps and names of the folders are followed.
    pub fn open_board_link(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(url) = link::allowed(url) else {
            return self.toast(Toast::warning(BAD_LINK), cx);
        };
        let lower = url.to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            cx.open_url(url);
        } else if lower.starts_with("dronte://") || lower.starts_with("selachi://") {
            self.open_app_link(url, cx);
        } else {
            let root = self.board_root(cx);
            self.open_own_link(url, root, window, cx);
        }
    }

    /// A `quetzal://` link or a `[[name]]` written somewhere of root `from_root`. Nothing is
    /// created or run.
    pub(crate) fn open_own_link(
        &mut self,
        url: &str,
        from_root: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // `?project=` is read as from outside.
        if url.starts_with("[[") || !url.contains('?') {
            let found = self.service.as_ref().map(|s| {
                let vault = s.read();
                let target = vault.board_links_target(url, from_root.unwrap_or(0));
                let board = matches!(&target, LinkTarget::File(p) if vault.board_at(p).is_some());
                (target, board)
            });
            match found {
                Some((LinkTarget::Note(id), _)) => return self.open_note(&id, window, cx),
                Some((LinkTarget::File(path), true)) => {
                    return self.open_canvas(path, window, cx);
                }
                Some((LinkTarget::File(_), false)) => {
                    return self.toast(Toast::warning(BAD_LINK), cx);
                }
                Some((LinkTarget::Missing, _)) => {
                    return self.toast(Toast::warning("No encontrado"), cx);
                }
                Some((LinkTarget::Uri(_), _)) | None => {}
            }
        }
        match eco::action_of_uri(url) {
            Ok(action) => self.perform(action, None, window, cx),
            Err(e) => self.toast(Toast::error(e), cx),
        }
    }

    /// A file of the tree dropped on the board at `at`: a live card, or a picture.
    fn drop_on_board(
        &mut self,
        file: FileRef,
        at: Point,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.canvas.view.read(cx);
        if view.in_conflict() {
            return self.notify_user(IN_CONFLICT, cx);
        }
        let open = view.path().map(Path::to_path_buf);
        let root = self.board_root(cx);
        let read_only = self.service.as_ref().is_some_and(|s| {
            let vault = s.read();
            root.and_then(|r| vault.roots().get(r))
                .is_some_and(|r| r.read_only)
        });
        if read_only {
            return self.notify_user("Esa carpeta es de solo lectura", cx);
        }
        self.canvas.card_at = at;
        match file {
            FileRef::Note { id, .. } => self.insert_note_card(&id, window, cx),
            FileRef::Attachment(path) if store::is_board(&path) => {
                if open.is_some_and(|open| crate::settings::same_folder(&open, &path)) {
                    self.toast(Toast::info("Esta pizarra ya está abierta"), cx);
                } else {
                    self.insert_board_card(&path, window, cx);
                }
            }
            FileRef::Attachment(path) if is_picture(&path) => {
                self.canvas.view.update(cx, |view, cx| {
                    view.drop_files(vec![path], at, window, cx);
                });
            }
            FileRef::Attachment(_) => {
                let message = "Solo se pueden soltar notas, pizarras e imágenes";
                self.toast(Toast::info(message), cx);
            }
        }
    }

    /// The card picker; the card goes to `at`.
    pub fn pick_card(&mut self, at: Point, window: &mut Window, cx: &mut Context<Self>) {
        self.canvas.card_at = at;
        self.open_palette(PaletteKind::Card, window, cx);
    }

    fn insert_card(&mut self, card: Option<NewCard>, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_board(window, cx);
        let Some(card) = card else {
            return self.toast(Toast::warning("No se pudo enlazar: hay otro igual"), cx);
        };
        let at = self.canvas.card_at;
        self.canvas.view.update(cx, |view, cx| {
            view.insert_card(&card, at, window, cx);
        });
    }

    pub(super) fn insert_note_card(
        &mut self,
        id: &NoteId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.board_root(cx);
        let card = self.service.as_ref().and_then(|s| {
            let vault = s.read();
            let note = vault.get(id)?;
            let kind = match note.kind {
                NoteKind::Task => "task",
                NoteKind::Plan => "plan",
                NoteKind::Document => "document",
                _ => "note",
            };
            Some(NewCard {
                link: vault.card_link_from(id, root)?,
                kind,
                title: note.title().to_string(),
            })
        });
        self.insert_card(card, window, cx);
    }

    pub(super) fn insert_board_card(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let root = self.board_root(cx).unwrap_or(0);
        let card = self.service.as_ref().and_then(|s| {
            let vault = s.read();
            let board = vault.board_at(path)?;
            let to = LinkTarget::File(board.path().to_path_buf());
            let spelled = format!("[[{}]]", board.rel_path);
            let link = vault
                .board_link(&board.id)
                .into_iter()
                .chain([spelled])
                .find(|l| vault.board_links_target(l, root) == to)?;
            Some(NewCard {
                link,
                kind: "board",
                title: board.title().to_string(),
            })
        });
        self.insert_card(card, window, cx);
    }

    /// "Agregar enlace".
    pub fn ask_link(&mut self, id: ElementId, window: &mut Window, cx: &mut Context<Self>) {
        let (field, subscription) = self.name_field("", window, cx);
        field.update(cx, |f, cx| {
            f.set_placeholder("https://…, quetzal://…, [[Nota]]", cx);
        });
        self.dialog = Some(Dialog::CanvasLink {
            id,
            field,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// `false` for a link that may not be opened: it is not written.
    pub(super) fn add_link(&mut self, id: ElementId, url: &str, cx: &mut Context<Self>) -> bool {
        let added = self
            .canvas
            .view
            .update(cx, |view, cx| view.set_link(id, Some(url), cx));
        if !added {
            self.toast(
                Toast::warning("Solo enlaces http, https, de las apps o [[Nota]]"),
                cx,
            );
        }
        added
    }

    /// After a rename: the open board is changed in memory, so what is not saved yet stays; the
    /// others are written off the UI thread, without the index.
    pub(crate) fn rewrite_boards(&mut self, rewrite: BoardRewrite, cx: &mut Context<Self>) {
        let open: Option<PathBuf> = self
            .canvas
            .view
            .read(cx)
            .path()
            .filter(|p| rewrite.boards.iter().any(|b| b == p))
            .map(Path::to_path_buf);
        let in_memory = open.filter(|path| {
            self.canvas.view.update(cx, |view, cx| {
                let applied = view.edit(cx, |editor| {
                    let commands = rewrite.commands(path, editor.scene());
                    commands.is_empty() || editor.apply(Command::Batch(commands)).is_ok()
                });
                applied == Some(true)
            })
        });
        let work = cx.background_spawn(async move {
            rewrite
                .boards
                .iter()
                .filter(|b| Some(*b) != in_memory.as_ref())
                .filter(|b| {
                    matches!(
                        rewrite.rewrite(b),
                        BoardOutcome::Changed | BoardOutcome::Failed(_)
                    )
                })
                .count()
        });
        cx.spawn(async move |this, cx| {
            let failed = work.await;
            // A failed update means the window is gone.
            let _ = this.update(cx, |app, cx| {
                if failed > 0 {
                    app.notify_user(format!("{failed} pizarras conservan el enlace antiguo"), cx);
                }
                app.canvas.view.update(cx, |view, cx| view.check_disk(cx));
                app.reload_canvases(cx);
            });
        })
        .detach();
    }
}
