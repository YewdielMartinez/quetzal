//! The pointer and the keyboard, turned into gestures of [`super::interact`], and the cursor they
//! show.

use gpui::{
    Context, CursorStyle, KeyDownEvent, KeyUpEvent, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Window,
};

use super::interact::{Env, Gesture, Mods, TextAt};
use super::keys::{self, Key};
use super::select::{self, Handle};
use super::tool::Tool;
use super::{CanvasEvent, CanvasView};

pub(super) fn point_of(p: Point<Pixels>) -> [f32; 2] {
    [f32::from(p.x), f32::from(p.y)]
}

fn mods(m: Modifiers) -> Mods {
    Mods {
        shift: m.shift,
        alt: m.alt,
        ctrl: m.control,
    }
}

impl CanvasView {
    pub(super) fn press(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.modal {
            return;
        }
        window.focus(&self.focus);
        (self.flyout, self.menu_at) = (None, None);
        if self.writing.is_some() {
            // A click outside ends the text, and nothing else.
            self.finish_writing(window, cx);
            if event.button == MouseButton::Left {
                return;
            }
        }
        if event.button == MouseButton::Middle || self.space || self.ui.tool() == Tool::Hand {
            self.pan = Some(point_of(event.position));
            cx.notify();
        } else if event.button == MouseButton::Left {
            let at = self.to_world(point_of(event.position));
            let (mods, clicks) = (mods(event.modifiers), event.click_count);
            // Ctrl + click follows any link; a double click, the card under it.
            let selecting = self.ui.tool() == Tool::Select && self.ui.draft.is_none();
            if selecting && (mods.ctrl || clicks >= 2) {
                if let Some((url, card)) = self.linked_at(at) {
                    if mods.ctrl || card {
                        self.open_link(url, cx);
                        return;
                    }
                }
            }
            self.act(window, cx, |ui, editor, env| {
                ui.down(editor, env, at, mods, clicks);
            });
        }
    }

    pub(super) fn moved(
        &mut self,
        event: &MouseMoveEvent,
        inside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pointer = inside.then(|| point_of(event.position));
        if self.holding && event.pressed_button.is_none() {
            // The release happened where it could not be seen.
            self.let_go(cx);
        }
        if let Some(last) = self.pan {
            if event.pressed_button.is_none() {
                self.pan = None;
            } else {
                let at = point_of(event.position);
                self.camera.pan(at[0] - last[0], at[1] - last[1]);
                self.pan = Some(at);
            }
            cx.notify();
            return;
        }
        let at = self.to_world(point_of(event.position));
        let held = mods(event.modifiers);
        if self.ui.press.is_some() {
            if event.pressed_button == Some(MouseButton::Left) {
                self.act(window, cx, |ui, editor, env| {
                    ui.drag(editor, env, at, held);
                });
            } else {
                // The release happened where it could not be seen.
                self.lift(at, held, window, cx);
            }
        } else if self.ui.draft.is_some() {
            if inside {
                self.act(window, cx, |ui, editor, env| {
                    ui.hover(editor, env, at, held);
                });
            }
        } else if inside && self.writing.is_none() && !self.modal {
            // Nothing changes on the board: only paint if the pointer is over something else.
            let (zoom, pen) = (self.camera.zoom, self.pen);
            let visible = self.camera.visible(self.size);
            let Some(board) = &mut self.board else {
                return;
            };
            let env = Env {
                zoom,
                pen,
                measure: &|_, _, _| 0.0,
                look: &self.prefs.look,
                visible,
                guides: self.prefs.guides,
                grid: self.prefs.grid,
            };
            if self.ui.hover(&mut board.editor, env, at, held) {
                cx.notify();
            }
        }
    }

    pub(super) fn release(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pan.take().is_some() {
            cx.notify();
        } else if self.ui.press.is_some() && event.button == MouseButton::Left {
            let at = self.to_world(point_of(event.position));
            self.lift(at, mods(event.modifiers), window, cx);
        }
    }

    fn lift(
        &mut self,
        at: eco_canvas::Point,
        mods: Mods,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let write = self.act(window, cx, |ui, editor, env| ui.up(editor, env, at, mods));
        if let Some(at) = write.flatten() {
            self.start_writing(at, window, cx);
        }
    }

    pub(super) fn space(&mut self, held: bool, cx: &mut Context<Self>) {
        if self.space != held {
            self.space = held;
            cx.notify();
        }
    }

    pub(super) fn key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Keys typed in a field bubble up to here.
        if !self.focus.is_focused(window) || self.modal {
            return;
        }
        // `@` is AltGr on many keyboards: it arrives as what it types.
        let typed = event.keystroke.key_char.as_deref();
        if typed == Some("@") || event.keystroke.key == "@" {
            if self.board.is_some() && self.ui.press.is_none() {
                self.settle(cx);
                cx.emit(CanvasEvent::PickCard(self.insert_point()));
                cx.stop_propagation();
            }
            return;
        }
        if event.keystroke.key == "space" {
            self.space(true, cx);
            return;
        }
        if event.keystroke.key == "escape" && self.flyout.take().is_some() {
            cx.notify();
            cx.stop_propagation();
            return;
        }
        let Some(key) = keys::key(&event.keystroke) else {
            return;
        };
        if self.board.is_none() {
            return;
        }
        if self.run_key(key, window, cx) {
            cx.stop_propagation();
        }
    }

    fn run_key(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // In the middle of a drag only Esc means something.
        if self.ui.press.is_some() && key != Key::Escape {
            return true;
        }
        match key {
            Key::Tool(tool) => self.set_tool(tool, false, cx),
            Key::Lock => self.set_tool(self.ui.tool(), !self.ui.locked(), cx),
            Key::Escape => {
                return self
                    .act(window, cx, |ui, editor, env| ui.escape(editor, env))
                    .unwrap_or(false);
            }
            Key::Enter => return self.enter(window, cx),
            Key::Delete => {
                if self.ui.draft.is_none() {
                    self.settle(cx);
                    self.act(window, cx, |ui, editor, _| ui.delete(editor));
                }
            }
            Key::Undo => self.undo(cx),
            Key::Redo => self.redo(cx),
            Key::SelectAll => {
                self.settle(cx);
                self.act(window, cx, |ui, editor, _| ui.select_all(editor.scene()));
            }
            Key::Nudge(by) => {
                self.act(window, cx, |ui, editor, _| ui.nudge(editor, by));
            }
            Key::Do(action) => self.run_action(action, window, cx),
        }
        true
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.ui.draft.is_some() {
            self.act(window, cx, |ui, editor, env| ui.finish_draft(editor, env));
            return true;
        }
        if let Some((_, _, true)) = self.selected_holder() {
            if let Some(url) = self.selected_link() {
                self.open_link(url, cx);
            }
            return true;
        }
        let [id] = self.ui.selection() else {
            return false;
        };
        let id = id.clone();
        self.settle(cx);
        self.start_writing(TextAt::Element(id), window, cx);
        true
    }

    pub(super) fn key_up(&mut self, event: &KeyUpEvent, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "space" => self.space(false, cx),
            "left" | "right" | "up" | "down" if self.ui.nudging => self.settle(cx),
            _ => {}
        }
    }

    pub(super) fn cursor(&self) -> Option<CursorStyle> {
        if self.pan.is_some() {
            return Some(CursorStyle::ClosedHand);
        }
        if self.space {
            return Some(CursorStyle::OpenHand);
        }
        let resize = |handle: (i8, i8), angle: f64| match select::direction(handle, angle) {
            0 => CursorStyle::ResizeLeftRight,
            1 => CursorStyle::ResizeUpLeftDownRight,
            2 => CursorStyle::ResizeUpDown,
            _ => CursorStyle::ResizeUpRightDownLeft,
        };
        if let Some(press) = &self.ui.press {
            match &press.gesture {
                Gesture::Resize { handle, frame, .. } => {
                    return Some(resize(*handle, frame.angle));
                }
                Gesture::Rotate { .. } | Gesture::Point { .. } => {
                    return Some(CursorStyle::ClosedHand);
                }
                Gesture::Move { .. } if press.moved => return Some(CursorStyle::ClosedHand),
                _ => {}
            }
        }
        match self.ui.tool() {
            Tool::Hand => Some(CursorStyle::OpenHand),
            Tool::Text => Some(CursorStyle::IBeam),
            Tool::Select => match self.ui.over {
                Some(Handle::Size(x, y)) => {
                    let angle = self
                        .editor()
                        .and_then(|e| select::frame(e.scene(), self.ui.selection()))
                        .map_or(0.0, |f| f.angle);
                    Some(resize((x, y), angle))
                }
                Some(Handle::Rotate) => Some(CursorStyle::OpenHand),
                Some(Handle::Point(_) | Handle::Middle(_)) => Some(CursorStyle::PointingHand),
                None => self.ui.hover.is_some().then_some(CursorStyle::PointingHand),
            },
            _ => Some(CursorStyle::Crosshair),
        }
    }
}
