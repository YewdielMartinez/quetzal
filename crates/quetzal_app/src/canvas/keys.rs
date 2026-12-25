//! What a key asks of the board. None of them act while a text field has the keyboard: they are
//! only listened to when the board itself is focused.

use eco_canvas::{Axis, Layer, Point};
use gpui::Keystroke;

use super::actions::Action;
use super::tool::Tool;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Key {
    Tool(Tool),
    /// Q: keep the tool.
    Lock,
    Escape,
    /// Enter: end the line being drawn, or write in the selected shape.
    Enter,
    Delete,
    Undo,
    Redo,
    SelectAll,
    Nudge(Point),
    Do(Action),
}

pub fn key(stroke: &Keystroke) -> Option<Key> {
    let m = stroke.modifiers;
    // AltGr arrives as Ctrl + Alt: typing, not a shortcut.
    if m.alt || m.platform || m.function {
        return None;
    }
    let name = stroke.key.as_str();
    if m.control {
        // Windows reports Shift + a bracket as the brace, without Shift.
        let order = |to| Some(Key::Do(Action::Order(to)));
        return match (name, m.shift) {
            ("c", false) => Some(Key::Do(Action::Copy)),
            ("x", false) => Some(Key::Do(Action::Cut)),
            ("v", false) => Some(Key::Do(Action::Paste)),
            ("d", false) => Some(Key::Do(Action::Duplicate)),
            ("g", true) => Some(Key::Do(Action::Ungroup)),
            ("l", true) => Some(Key::Do(Action::ToggleLock)),
            ("'", false) => Some(Key::Do(Action::Grid)),
            // Spanish keyboards have no bracket without AltGr: the arrows do the same.
            ("]", false) | ("up", false) => order(Layer::Forward),
            ("[", false) | ("down", false) => order(Layer::Backward),
            ("]" | "up", true) | ("}", _) => order(Layer::Front),
            ("[" | "down", true) | ("{", _) => order(Layer::Back),
            ("z", false) => Some(Key::Undo),
            ("z", true) | ("y", false) => Some(Key::Redo),
            ("a", false) => Some(Key::SelectAll),
            _ => None,
        };
    }
    if m.shift && name == "h" {
        return Some(Key::Do(Action::Flip(Axis::Horizontal)));
    }
    if m.shift && name == "v" {
        return Some(Key::Do(Action::Flip(Axis::Vertical)));
    }
    let step = if m.shift { 10.0 } else { 1.0 };
    Some(match name {
        "escape" => Key::Escape,
        "enter" if !m.shift => Key::Enter,
        "delete" | "backspace" => Key::Delete,
        "left" => Key::Nudge([-step, 0.0]),
        "right" => Key::Nudge([step, 0.0]),
        "up" => Key::Nudge([0.0, -step]),
        "down" => Key::Nudge([0.0, step]),
        "q" => Key::Lock,
        // Excalidraw's key for a picture.
        "9" => Key::Do(Action::InsertImage),
        other => Key::Tool(Tool::of_key(other)?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str) -> Option<Key> {
        key(&Keystroke::parse(text).unwrap())
    }

    #[test]
    fn letters_numbers_and_shortcuts() {
        assert_eq!(run("r"), Some(Key::Tool(Tool::Rectangle)));
        assert_eq!(run("0"), Some(Key::Tool(Tool::Eraser)));
        assert_eq!(run("ctrl-z"), Some(Key::Undo));
        assert_eq!(run("ctrl-shift-z"), Some(Key::Redo));
        assert_eq!(run("ctrl-y"), Some(Key::Redo));
        assert_eq!(run("shift-left"), Some(Key::Nudge([-10.0, 0.0])));
        assert_eq!(run("down"), Some(Key::Nudge([0.0, 1.0])));
        let order = |to| Some(Key::Do(Action::Order(to)));
        assert_eq!(run("ctrl-]"), order(Layer::Forward));
        assert_eq!(run("ctrl-{"), order(Layer::Back));
        assert_eq!(run("ctrl-shift-up"), order(Layer::Front));
        assert_eq!(
            run("shift-h"),
            Some(Key::Do(Action::Flip(Axis::Horizontal)))
        );
        assert_eq!(run("h"), Some(Key::Tool(Tool::Hand)));
        assert_eq!(run("ctrl-shift-g"), Some(Key::Do(Action::Ungroup)));
        // The app's own shortcuts are left alone.
        for other in [
            "ctrl-e",
            "ctrl-g",
            "ctrl-b",
            "ctrl-s",
            "alt-r",
            "ctrl-alt-q",
            "space",
        ] {
            assert_eq!(run(other), None, "{other}");
        }
    }
}
