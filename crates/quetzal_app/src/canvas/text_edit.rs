//! Writing on the board: a `TextField` of motion-kit laid over the text, with its font at the
//! zoom of the view.
//!
//! What is typed goes to the board at once, inside one `begin` … `commit`: each change starts
//! over from how the board was (`cancel`, `begin`), so a shape that grew shrinks back and nothing
//! has to be collected at the end. Whatever interrupts (saving, leaving, closing) only commits.

use eco_canvas::{Command, Editor, Element, ElementId, Kind, Text, TextAlign};
use gpui::{div, prelude::*, px, AnyElement, Context, Entity, Subscription, Window};
use mk_theme::Theme;
use mk_ui::{EnterMode, TextField, TextFieldEvent};

use super::fit;
use super::interact::{Interaction, TextAt};
use super::link;
use super::look::{self, Look};
use super::{draw, text, CanvasView};

pub(super) struct Writing {
    /// The text element, which may not be on the board yet.
    pub id: ElementId,
    /// The element as it was, which places the field while the board has none (nothing typed
    /// yet, or all deleted).
    element: Element,
    /// To be added once something is typed.
    fresh: bool,
    /// The text it had.
    before: String,
    field: Entity<TextField>,
    _events: Subscription,
}

impl Writing {
    pub fn set_theme(&self, theme: Theme, cx: &mut Context<CanvasView>) {
        self.field.update(cx, |f, cx| f.set_theme(theme, cx));
    }

    /// Leaves selected what was written in.
    pub fn select(&self, ui: &mut Interaction, editor: &Editor) {
        let container = match &self.element.kind {
            Kind::Text(t) => t.container.clone(),
            _ => None,
        };
        let chosen = container
            .into_iter()
            .chain([self.id.clone()])
            .find(|id| editor.scene().get(id).is_some());
        ui.select(chosen.into_iter().collect());
    }
}

/// The text element to edit at `at`, and the one to create if there is none yet.
fn target(
    editor: &mut Editor,
    at: TextAt,
    pen: crate::settings::CanvasStroke,
    look: &Look,
) -> Option<(ElementId, Option<Element>)> {
    let (point, container) = match at {
        TextAt::Point(point) => (point, None),
        TextAt::Element(id) => {
            // The words of a card are its target's.
            if link::holder(editor.scene(), &id).is_some_and(link::is_card) {
                return None;
            }
            let element = editor.scene().get(&id)?.clone();
            if element.locked {
                return None;
            }
            if matches!(element.kind, Kind::Text(_)) {
                return Some((id, None));
            }
            if let Some(text) = fit::text_in(editor, &id) {
                return (!editor.scene().get(&text)?.locked).then_some((text, None));
            }
            match element.kind {
                Kind::Rectangle | Kind::Diamond | Kind::Ellipse | Kind::Arrow(_) => {
                    (element.center(), Some(id))
                }
                _ => return None,
            }
        }
    };
    let id = editor.rng().element_id();
    let seed = editor.rng().seed();
    let mut element = draw::text(id.clone(), point, container, pen, seed);
    look::dress(&mut element, look);
    Some((id, Some(element)))
}

impl CanvasView {
    pub(super) fn start_writing(
        &mut self,
        at: TextAt,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settle(cx);
        let (pen, look) = (self.pen, self.prefs.look.clone());
        let Some(Some((id, fresh))) = self.change(cx, |ui, editor| {
            let found = target(editor, at, pen, &look)?;
            ui.select(Vec::new());
            editor.begin();
            Some(found)
        }) else {
            return;
        };
        let new = fresh.is_some();
        let Some(element) = fresh.or_else(|| Some((**self.editor()?.scene().get(&id)?).clone()))
        else {
            self.settle(cx);
            return;
        };
        let before = match &element.kind {
            Kind::Text(t) => t.original.replace('\r', ""),
            _ => String::new(),
        };
        let (field, events) = self.text_field(&before, window, cx);
        window.focus(&gpui::Focusable::focus_handle(field.read(cx), cx));
        self.writing = Some(Writing {
            id,
            element,
            fresh: new,
            before,
            field,
            _events: events,
        });
        self.style_field(cx);
        cx.notify();
    }

    /// Ends the text being typed; an empty one leaves nothing.
    pub fn finish_writing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.writing.is_none() {
            return;
        }
        self.settle(cx);
        window.focus(&self.focus);
        cx.notify();
    }

    /// What the field says now, onto the board.
    fn typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(writing) = &self.writing else {
            return;
        };
        let typed = writing.field.read(cx).text().to_string();
        let id = writing.id.clone();
        let fresh = writing.fresh.then(|| writing.element.clone());
        let same = typed == writing.before;
        self.act(window, cx, |_, editor, env| {
            editor.cancel();
            editor.begin();
            // Untouched text is not wrapped again.
            if same && fresh.is_none() {
                return;
            }
            if typed.trim().is_empty() {
                if fresh.is_none() {
                    let _ = editor.apply(Command::Remove(vec![id]));
                }
                return;
            }
            if let Some(element) = fresh {
                if editor.apply(Command::Add(vec![element])).is_err() {
                    return;
                }
            }
            fit::layout(editor, &id, Some(&typed), env.measure);
        });
    }

    /// The element on the board, or the copy kept while it is not there.
    fn written<'a>(&'a self, element: &'a Element) -> &'a Element {
        self.editor()
            .and_then(|e| e.scene().get(&element.id))
            .map_or(element, |e| &**e)
    }

    /// The font size on screen.
    fn font_px(&self, element: &Element) -> f32 {
        let size = match &self.written(element).kind {
            Kind::Text(t) => t.font_size,
            _ => draw::FONT_SIZE,
        };
        text::quantize((size * self.camera.zoom) as f32).max(1.0)
    }

    fn text_field(
        &self,
        content: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<TextField>, Subscription) {
        let theme = self.theme;
        let field = cx.new(|cx| {
            TextField::area(theme, cx)
                .bare()
                .enter_mode(EnterMode::Newline)
                .lines(1, 10_000)
                .with_text(content)
        });
        let events = cx.subscribe_in(
            &field,
            window,
            |view, from, event, window, cx| match event {
                TextFieldEvent::Changed => view.typed(window, cx),
                TextFieldEvent::Cancel | TextFieldEvent::Submit => view.finish_writing(window, cx),
                // The focus went elsewhere: what was typed stays.
                TextFieldEvent::Blur if view.writing.as_ref().is_some_and(|w| &w.field == from) => {
                    view.settle(cx);
                }
                _ => {}
            },
        );
        (field, events)
    }

    /// Gives the field the look of its text at the zoom of the view. Its text, caret and
    /// history stay.
    fn style_field(&self, cx: &mut Context<Self>) {
        let Some(writing) = &self.writing else {
            return;
        };
        let element = self.written(&writing.element);
        let Kind::Text(words) = &element.kind else {
            return;
        };
        let size = self.font_px(&writing.element);
        let line = size * words.line_height as f32;
        let family = text::family_name(&self.theme, words.font_family);
        let style = &element.style;
        let color = self.palette().resolve(&style.stroke_color, style.opacity);
        let align = match words.align {
            TextAlign::Left => gpui::TextAlign::Left,
            TextAlign::Center => gpui::TextAlign::Center,
            TextAlign::Right => gpui::TextAlign::Right,
        };
        writing.field.update(cx, |f, cx| {
            f.set_font_size(size, cx);
            f.set_line_height(line, cx);
            f.set_font_family(Some(family), cx);
            f.set_text_color(color, cx);
            f.set_text_align(align, cx);
        });
    }

    /// The width of the field on screen: that of the room the text is wrapped in, so it breaks
    /// and aligns as it is painted. Free text that grows gets room to spare on the open side.
    fn field_width(&self, element: &Element, words: &Text, typed: bool, window: &Window) -> f32 {
        let zoom = self.camera.zoom as f32;
        let px_now = self.font_px(element);
        let container = words
            .container
            .as_ref()
            .and_then(|c| self.editor()?.scene().get(c));
        match container {
            Some(shape) if matches!(shape.kind, Kind::Arrow(_) | Kind::Line(_)) => {
                let room = shape.local_bounds().w * 0.7;
                (room.max(words.font_size * 11.0) as f32) * zoom + 1.0
            }
            Some(shape) => {
                let r = shape.local_bounds();
                let room = fit::usable(&shape.kind, r.w, r.h)[0] as f32;
                (room * zoom).max(px_now * 2.0) + 1.0
            }
            None if words.auto_resize => {
                let lines = if typed { words.text.as_str() } else { "" };
                let widest = text::lines(lines)
                    .map(|l| {
                        let size = f64::from(px_now);
                        text::width(window, &self.theme, &l, words.font_family, size)
                    })
                    .fold(0.0, f64::max) as f32;
                widest + px_now * 2.0
            }
            None => element.local_bounds().w as f32 * zoom + 1.0,
        }
    }

    #[cfg(test)]
    pub(super) fn writing_field(&self) -> Option<gpui::EntityId> {
        self.writing.as_ref().map(|w| w.field.entity_id())
    }

    /// The field over its text.
    pub(super) fn writing_overlay(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.style_field(cx);
        let writing = self.writing.as_ref()?;
        let typed = self
            .editor()
            .is_some_and(|e| e.scene().get(&writing.element.id).is_some());
        let element = self.written(&writing.element);
        let Kind::Text(words) = &element.kind else {
            return None;
        };
        let width = self.field_width(element, words, typed, window);
        let b = element.local_bounds();
        let [left, y] = self.camera.to_screen([b.x, b.y]);
        let [right, _] = self.camera.to_screen([b.x + b.w, b.y]);
        // The same point of the box holds the text while it is typed and when it is painted.
        let x = match words.align {
            TextAlign::Left => left,
            TextAlign::Center => (left + right - width) / 2.0,
            TextAlign::Right => right - width,
        };
        Some(
            div()
                .id("canvas-writing")
                .debug_selector(|| "canvas-writing".into())
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(width))
                // Clicks in the field are not clicks on the board.
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(writing.field.clone())
                .into_any_element(),
        )
    }
}
