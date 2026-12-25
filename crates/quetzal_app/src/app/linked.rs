//! "Vinculado desde": the boards that point at a note or task, and what a board links with.

use std::path::{Path, PathBuf};

use eco_link::LinkUri;
use gpui::{AppContext as _, Context, Window};
use quetzal_vault::{Card, CardKind, LinkTarget, NoteId, TaskId, Vault};

use super::QuetzalApp;
use crate::icons::AppIcon;
use crate::service;

/// A board that points at what is on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardRef {
    pub path: PathBuf,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SideTarget {
    Note(NoteId),
    Board(PathBuf),
    /// As written in the board.
    Link(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideRow {
    pub label: String,
    pub icon: AppIcon,
    /// `None`: not found.
    pub target: Option<SideTarget>,
}

/// What the open board links with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoardSide {
    pub path: PathBuf,
    pub from: Vec<SideRow>,
    pub to: Vec<SideRow>,
}

pub fn boards_linking(vault: &Vault, id: &NoteId) -> Vec<BoardRef> {
    vault
        .boards_linking(id)
        .into_iter()
        .map(|b| BoardRef {
            path: b.path().to_path_buf(),
            title: b.title().to_string(),
        })
        .collect()
}

/// What a link that leads nowhere was after, without the address around it.
fn written_name(link: &str) -> String {
    let path = match link.parse::<LinkUri>() {
        Ok(LinkUri::QuetzalNote { path } | LinkUri::QuetzalCanvas { path }) => path,
        _ => link.trim_matches(['[', ']']).to_string(),
    };
    let name = Path::new(&path)
        .file_stem()
        .filter(|_| !path.contains("://"));
    name.map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned())
}

pub fn side_of(vault: &Vault, path: &Path) -> BoardSide {
    let mut side = BoardSide {
        path: path.to_path_buf(),
        ..BoardSide::default()
    };
    let Some(board) = vault.board_at(path) else {
        return side;
    };
    let id = board.id.clone();
    let mut seen = Vec::new();
    for incoming in vault.board_linked_from(&id) {
        if seen.contains(&incoming.from) {
            continue;
        }
        seen.push(incoming.from.clone());
        if let Some(note) = vault.get(&incoming.from) {
            side.from.push(SideRow {
                label: note.title().to_string(),
                icon: AppIcon::Note,
                target: Some(SideTarget::Note(incoming.from)),
            });
        }
    }
    side.from.extend(
        vault
            .boards_linking_board(&id)
            .into_iter()
            .map(|b| SideRow {
                label: b.title().to_string(),
                icon: AppIcon::Canvas,
                target: Some(SideTarget::Board(b.path().to_path_buf())),
            }),
    );
    for (written, _) in vault.board_links(&id) {
        let row = match vault.card(&written, Some(board.root)) {
            Card::Found(info) => SideRow {
                label: info.title,
                icon: match info.kind {
                    CardKind::Task => AppIcon::Task,
                    CardKind::Plan => AppIcon::Plan,
                    CardKind::Document => AppIcon::Document,
                    CardKind::Board => AppIcon::Canvas,
                    CardKind::Table => AppIcon::LinkDronte,
                    CardKind::Chat => AppIcon::LinkSelachi,
                    CardKind::File => AppIcon::Attachment,
                    CardKind::Note => AppIcon::Note,
                },
                target: Some(match info.target {
                    LinkTarget::Note(id) => SideTarget::Note(id),
                    LinkTarget::File(p) if info.kind == CardKind::Board => SideTarget::Board(p),
                    _ => SideTarget::Link(written),
                }),
            },
            Card::Missing => SideRow {
                label: written_name(&written),
                icon: AppIcon::Attachment,
                target: None,
            },
        };
        // A note reached by two spellings is one.
        if !side.to.contains(&row) {
            side.to.push(row);
        }
    }
    side
}

impl QuetzalApp {
    /// The button of the board's header.
    pub fn toggle_board_links(&mut self, cx: &mut Context<Self>) {
        self.canvas.side_shown = !self.canvas.side_shown;
        self.canvas.side = None;
        self.refresh_side(cx);
        cx.notify();
    }

    pub(super) fn refresh_side(&mut self, cx: &mut Context<Self>) {
        if !self.canvas.side_shown {
            return;
        }
        let path = self.canvas.view.read(cx).path().map(Path::to_path_buf);
        let (Some(path), Some(service)) = (path, &self.service) else {
            return;
        };
        let shared = service.shared();
        let work = cx.background_spawn(async move { side_of(&service::read(&shared), &path) });
        self.canvas.side_task = Some(cx.spawn(async move |this, cx| {
            let side = work.await;
            // A failed update means the window is gone.
            let _ = this.update(cx, |app, cx| {
                app.canvas.side = Some(side);
                cx.notify();
            });
        }));
    }

    pub fn open_side(&mut self, target: SideTarget, window: &mut Window, cx: &mut Context<Self>) {
        match target {
            SideTarget::Note(id) => self.open_note(&id, window, cx),
            SideTarget::Board(path) => self.open_canvas(path, window, cx),
            SideTarget::Link(url) => self.open_board_link(&url, window, cx),
        }
    }

    #[cfg(test)]
    pub(crate) fn cards_asked(&self) -> bool {
        self.canvas.card_key.is_some()
    }

    #[cfg(test)]
    pub(crate) fn task_boards_read(&self) -> &[BoardRef] {
        &self.canvas.task_boards
    }

    /// The boards that point at a task, read again only when the task or the index changes.
    pub(crate) fn task_boards(&mut self, task: &TaskId, cx: &mut Context<Self>) -> Vec<BoardRef> {
        let Some(service) = &self.service else {
            return Vec::new();
        };
        let key = (task.clone(), service.read().revision());
        if self.canvas.task_key.as_ref() != Some(&key) {
            let other = self.canvas.task_key.as_ref().is_none_or(|k| k.0 != key.0);
            if other {
                self.canvas.task_boards.clear();
            }
            let (shared, task) = (service.shared(), task.clone());
            self.canvas.task_key = Some(key);
            let work = cx.background_spawn(async move {
                let vault = service::read(&shared);
                let id = vault.task_by_id(&task).map(|n| n.id.clone());
                id.map_or_else(Vec::new, |id| boards_linking(&vault, &id))
            });
            self.canvas.task_load = Some(cx.spawn(async move |this, cx| {
                let boards = work.await;
                let _ = this.update(cx, |app, cx| {
                    app.canvas.task_boards = boards;
                    cx.notify();
                });
            }));
        }
        self.canvas.task_boards.clone()
    }
}
