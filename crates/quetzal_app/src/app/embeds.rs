//! The boards embedded in the note on screen. They are looked up and read off the UI thread when
//! the note, its embeds or the index change, never while idle; those of other notes are dropped.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{AppContext as _, Context, Task};
use quetzal_vault::NoteId;

use super::QuetzalApp;
use crate::canvas::embed::{Drawing, Stamp};
use crate::canvas::store;
use crate::markdown::{Block, BlockKind};
use crate::service;

/// A target as written, and the width asked for.
pub type Target = (String, Option<u32>);

pub enum Embed {
    /// It names a note: the link stays.
    Note,
    Missing,
    /// The file is there and cannot be read.
    Damaged {
        path: PathBuf,
        name: String,
        stamp: Stamp,
    },
    Board {
        path: PathBuf,
        name: String,
        stamp: Stamp,
        drawing: Rc<RefCell<Drawing>>,
    },
}

impl Embed {
    /// The window forgets the pictures of a board no longer shown.
    fn release(self, cx: &mut Context<QuetzalApp>) {
        let Self::Board { drawing, .. } = self else {
            return;
        };
        let images = {
            let mut drawing = drawing.borrow_mut();
            drawing.pictures.clear();
            drawing.pictures.take_dropped()
        };
        if !images.is_empty() {
            cx.defer(move |cx| {
                for image in images {
                    cx.drop_image(image, None);
                }
            });
        }
    }

    fn known(&self) -> Option<(&PathBuf, Stamp)> {
        match self {
            Self::Board { path, stamp, .. } | Self::Damaged { path, stamp, .. } => {
                Some((path, *stamp))
            }
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct Embeds {
    pub shown: HashMap<Target, Embed>,
    /// Bumped when the index changes.
    epoch: u64,
    key: Option<(NoteId, Vec<Target>, u64)>,
    task: Option<Task<()>>,
}

impl Embeds {
    pub fn changed(&mut self) {
        self.epoch += 1;
    }

    /// Nothing is being looked up.
    #[cfg(test)]
    pub fn idle(&self) -> bool {
        self.task.is_none()
    }
}

fn targets(blocks: &[Block]) -> Vec<Target> {
    let mut out: Vec<Target> = Vec::new();
    for block in blocks {
        if let BlockKind::Embed { target, width } = &block.kind {
            let target = (target.clone(), *width);
            if !out.contains(&target) {
                out.push(target);
            }
        }
    }
    out
}

/// What became of a target, ready to cross threads.
enum Found {
    Note,
    Missing,
    Same,
    Read(PathBuf, String, Stamp, Option<Box<Drawing>>),
}

impl QuetzalApp {
    /// Called before the preview is drawn: cheap when nothing changed.
    pub(crate) fn sync_embeds(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.active() else {
            return;
        };
        let targets = targets(&tab.blocks);
        let key = (tab.id.clone(), targets, self.embeds.epoch);
        if self.embeds.key.as_ref() == Some(&key) {
            return;
        }
        let Some(service) = &self.service else {
            return;
        };
        let shared = service.shared();
        let (note, targets) = (key.0.clone(), key.1.clone());
        self.embeds.key = Some(key);
        // What is already read is not read again while its file is the same.
        let known: HashMap<Target, (PathBuf, Stamp)> = self
            .embeds
            .shown
            .iter()
            .filter_map(|(target, e)| {
                let (path, stamp) = e.known()?;
                Some((target.clone(), (path.clone(), stamp)))
            })
            .collect();
        let gone: Vec<Target> = self
            .embeds
            .shown
            .keys()
            .filter(|t| !targets.contains(t))
            .cloned()
            .collect();
        for target in gone {
            if let Some(old) = self.embeds.shown.remove(&target) {
                old.release(cx);
            }
        }
        if targets.is_empty() {
            self.embeds.task = None;
            return;
        }
        let work = cx.background_spawn(async move {
            targets
                .into_iter()
                .map(|target| {
                    let found = find(&shared, &note, &target.0, known.get(&target));
                    (target, found)
                })
                .collect::<Vec<_>>()
        });
        self.embeds.task = Some(cx.spawn(async move |this, cx| {
            let found = work.await;
            // A failed update means the window is gone.
            let _ = this.update(cx, |app, cx| {
                for (target, found) in found {
                    let embed = match found {
                        Found::Same => continue,
                        Found::Note => Embed::Note,
                        Found::Missing => Embed::Missing,
                        Found::Read(path, name, stamp, Some(drawing)) => Embed::Board {
                            path,
                            name,
                            stamp,
                            drawing: Rc::new(RefCell::new(*drawing)),
                        },
                        Found::Read(path, name, stamp, None) => {
                            Embed::Damaged { path, name, stamp }
                        }
                    };
                    if let Some(old) = app.embeds.shown.insert(target, embed) {
                        old.release(cx);
                    }
                }
                app.embeds.task = None;
                cx.notify();
            });
        }));
    }
}

fn find(
    shared: &Arc<std::sync::RwLock<quetzal_vault::Vault>>,
    note: &NoteId,
    target: &str,
    known: Option<&(PathBuf, Stamp)>,
) -> Found {
    let (path, root) = {
        let vault = service::read(shared);
        if vault.resolve_link_from(target, note).is_some() {
            return Found::Note;
        }
        let root = vault.get(note).map(|n| n.root);
        match vault.resolve_board(target, root) {
            Some(board) => (board.path().to_path_buf(), board.root),
            None => return Found::Missing,
        }
    };
    let Some(stamp) = std::fs::metadata(&path)
        .ok()
        .and_then(|m| Some((m.modified().ok()?, m.len())))
    else {
        return Found::Missing;
    };
    if known.is_some_and(|(p, s)| p == &path && *s == stamp) {
        return Found::Same;
    }
    // The lock is not held while the file is read.
    let drawing = Drawing::read(&path, |links| {
        service::read(shared).cards(links, Some(root))
    });
    let name = store::name_of(&path);
    Found::Read(path, name, stamp, drawing.map(Box::new))
}
