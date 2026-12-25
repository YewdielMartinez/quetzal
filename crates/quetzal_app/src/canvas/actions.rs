//! What can be done to the selection or the board from a key, the panel or the context menu.

use eco_canvas::{Align, Axis, Command, Editor, ElementId, Kind, Layer};
use gpui::{Context, Window};

use super::interact::{Env, Interaction};
use super::{fit, CanvasEvent, CanvasView};

/// How far a duplicate lands from its original.
const OFFSET: f64 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Cut,
    Copy,
    Paste,
    Duplicate,
    Delete,
    Order(Layer),
    Group,
    Ungroup,
    ToggleLock,
    Flip(Axis),
    Align(Align),
    Distribute(Axis),
    SelectAll,
    FitAll,
    Grid,
    Guides,
    ConvertToTasks,
    OpenLink,
    AddLink,
    RemoveLink,
    InsertImage,
    Export,
    CopyImage,
}

impl Interaction {
    fn run_command(&mut self, editor: &mut Editor, env: Env, command: Option<Command>) {
        let Some(command) = command else {
            return;
        };
        editor.begin();
        let _ = editor.apply(command);
        fit::refit(editor, &self.selection, env.measure);
        editor.commit();
        self.prune(editor.scene());
    }

    /// Copies of the selection, a little aside, which become the selection.
    fn duplicate(&mut self, editor: &mut Editor) {
        let copies = editor.copies(&self.selection, [OFFSET, OFFSET]);
        let ids: Vec<ElementId> = copies
            .iter()
            .filter(|e| !matches!(&e.kind, Kind::Text(t) if t.container.is_some()))
            .map(|e| e.id.clone())
            .collect();
        if !ids.is_empty() && editor.apply(Command::Add(copies)).is_ok() {
            self.selection = ids;
        }
    }

    fn edit_selection(&mut self, editor: &mut Editor, env: Env, action: Action) {
        let ids = self.selection.clone();
        if ids.is_empty() {
            return;
        }
        let command = match action {
            Action::Order(to) => Some(Command::Order { ids, to }),
            Action::Group => Some(Command::Group(ids)),
            Action::Ungroup => Some(Command::Ungroup(ids)),
            Action::ToggleLock => {
                let locked = ids
                    .iter()
                    .all(|id| editor.scene().get(id).is_some_and(|e| e.locked));
                Some(Command::Lock {
                    ids,
                    locked: !locked,
                })
            }
            Action::Flip(axis) => eco_canvas::flip(editor.scene(), &ids, axis),
            Action::Align(to) => eco_canvas::align(editor.scene(), &ids, to),
            Action::Distribute(axis) => eco_canvas::distribute(editor.scene(), &ids, axis),
            Action::Delete => Some(Command::Remove(ids)),
            Action::Duplicate => {
                self.duplicate(editor);
                None
            }
            _ => None,
        };
        self.run_command(editor, env, command);
    }
}

impl CanvasView {
    pub fn run_action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if self.board.is_none() || self.ui.press.is_some() {
            return;
        }
        match action {
            Action::Copy => self.copy(cx),
            Action::Cut => self.cut(window, cx),
            Action::Paste => self.paste(window, cx),
            Action::SelectAll => {
                self.settle(cx);
                self.act(window, cx, |ui, editor, _| ui.select_all(editor.scene()));
            }
            Action::FitAll => self.fit(cx),
            Action::InsertImage => self.pick_images(window, cx),
            Action::Export | Action::CopyImage => {
                self.settle(cx);
                cx.emit(if action == Action::Export {
                    CanvasEvent::Export
                } else {
                    CanvasEvent::CopyImage
                });
            }
            Action::ConvertToTasks => {
                self.settle(cx);
                cx.emit(CanvasEvent::Convert);
            }
            Action::OpenLink => {
                if let Some(url) = self.selected_link() {
                    self.open_link(url, cx);
                }
            }
            Action::AddLink => {
                self.settle(cx);
                if let Some((id, ..)) = self.selected_holder() {
                    cx.emit(CanvasEvent::EditLink(id));
                }
            }
            Action::RemoveLink => {
                if let Some((id, ..)) = self.selected_holder() {
                    self.set_link(id, None, cx);
                }
            }
            Action::Grid | Action::Guides => {
                if action == Action::Grid {
                    self.prefs.grid = !self.prefs.grid;
                } else {
                    self.prefs.guides = !self.prefs.guides;
                }
                cx.emit(CanvasEvent::Prefs(self.prefs.clone()));
                cx.notify();
            }
            _ => {
                self.settle(cx);
                self.act(window, cx, |ui, editor, env| {
                    ui.edit_selection(editor, env, action);
                });
            }
        }
    }
}
