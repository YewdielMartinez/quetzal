//! Wrapping text with the real font and making shapes large enough for theirs, with the usable
//! areas of `eco_canvas` (and Excalidraw): smaller inside diamonds and ellipses.

use std::f64::consts::SQRT_2;

use eco_canvas::{Command, Editor, Element, ElementId, Kind, Rect};

/// The width of one line: `(line, font family, font size)`.
pub type Measure<'a> = &'a dyn Fn(&str, u32, f64) -> f64;

const PADDING: f64 = 5.0;

/// Breaks `text` between words, and inside words longer than a line, so no line passes `max`.
/// The line breaks already there stay.
pub fn wrap(text: &str, max: f64, width: impl Fn(&str) -> f64) -> String {
    let mut out: Vec<String> = Vec::new();
    for paragraph in text.split('\n') {
        let mut line: Option<String> = None;
        for word in paragraph.split(' ') {
            if let Some(current) = &mut line {
                let longer = format!("{current} {word}");
                if width(&longer) <= max {
                    *current = longer;
                    continue;
                }
                out.push(std::mem::take(current));
            }
            let mut piece = String::new();
            for c in word.chars() {
                piece.push(c);
                if width(&piece) > max && piece.chars().count() > 1 {
                    piece.pop();
                    out.push(std::mem::replace(&mut piece, c.to_string()));
                }
            }
            line = Some(piece);
        }
        out.push(line.unwrap_or_default());
    }
    out.join("\n")
}

/// The room for text in a shape of this size.
pub fn usable(kind: &Kind, w: f64, h: f64) -> [f64; 2] {
    let k = |v: f64| match kind {
        Kind::Ellipse => (v * SQRT_2 / 2.0).round(),
        Kind::Diamond => (v / 2.0).round(),
        _ => v,
    };
    [k(w) - PADDING * 2.0, k(h) - PADDING * 2.0]
}

/// The smallest side of a shape with `room` for text along it.
fn needed(kind: &Kind, room: f64) -> f64 {
    let side = room + PADDING * 2.0;
    match kind {
        Kind::Ellipse => (side * SQRT_2).ceil(),
        Kind::Diamond => (side * 2.0).ceil(),
        _ => side.ceil(),
    }
}

fn block(lines: &str, line_px: f64, width: impl Fn(&str) -> f64) -> [f64; 2] {
    let mut widest = 0.0_f64;
    let mut count = 0.0;
    for line in lines.split('\n') {
        widest = widest.max(width(line));
        count += 1.0;
    }
    [widest, count * line_px]
}

/// Grows a shape so it has at least this size; an upright one keeps its top left corner, a turned
/// one its middle.
fn grow(editor: &mut Editor, shape: &Element, w: f64, h: f64) {
    let from = shape.local_bounds();
    let (w, h) = (w.max(from.w), h.max(from.h));
    if w <= from.w && h <= from.h {
        return;
    }
    let turned = shape.angle != 0.0;
    let to = Rect {
        x: from.x - if turned { (w - from.w) / 2.0 } else { 0.0 },
        y: from.y - if turned { (h - from.h) / 2.0 } else { 0.0 },
        w,
        h,
    };
    // A locked shape stays as it is.
    let _ = editor.apply(Command::Resize {
        ids: vec![shape.id.clone()],
        from,
        to,
    });
}

/// Wraps and measures the text element `id`, with `typed` as its new content if given, and grows
/// its shape when it does not fit. Part of the drag in progress, if there is one.
pub fn layout(editor: &mut Editor, id: &ElementId, typed: Option<&str>, measure: Measure) {
    let Some(element) = editor.scene().get(id).cloned() else {
        return;
    };
    let Kind::Text(text) = &element.kind else {
        return;
    };
    if element.locked {
        return;
    }
    let typed = typed.unwrap_or(&text.original).replace('\r', "");
    let width = |line: &str| {
        measure(
            &line.replace('\t', "    "),
            text.font_family,
            text.font_size,
        )
    };
    let line_px = text.font_size * text.line_height;
    let container = text
        .container
        .as_ref()
        .and_then(|c| editor.scene().get(c))
        .cloned();
    let shown = match &container {
        Some(shape) if matches!(shape.kind, Kind::Arrow(_) | Kind::Line(_)) => {
            let room = (shape.local_bounds().w * 0.7).max(text.font_size * 11.0);
            wrap(&typed, room, width)
        }
        Some(shape) => {
            let glyph = typed
                .chars()
                .filter(|c| *c != '\n')
                .map(|c| width(&c.to_string()))
                .fold(0.0, f64::max);
            let r = shape.local_bounds();
            let w = r.w.max(needed(&shape.kind, glyph));
            let shown = wrap(&typed, usable(&shape.kind, w, r.h)[0], width);
            let h = block(&shown, line_px, width)[1];
            grow(editor, shape, w, needed(&shape.kind, h));
            shown
        }
        None if text.auto_resize => typed.clone(),
        None => wrap(&typed, element.rect.w.max(text.font_size), width),
    };
    let mut size = block(&shown, line_px, width);
    if container.is_none() && !text.auto_resize {
        size[0] = element.rect.w;
    }
    let _ = editor.apply(Command::SetText {
        id: id.clone(),
        text: shown,
        original: Some(typed),
        size,
    });
}

/// The text element written in `shape`.
pub fn text_in(editor: &Editor, shape: &ElementId) -> Option<ElementId> {
    let scene = editor.scene();
    scene
        .get(shape)?
        .bound
        .iter()
        .find(|b| b.kind == eco_canvas::BoundKind::Text && scene.get(&b.id).is_some())
        .map(|b| b.id.clone())
}

/// After sizes or fonts changed: lays out again the texts among `ids` and those inside them.
pub fn refit(editor: &mut Editor, ids: &[ElementId], measure: Measure) {
    for id in ids {
        if let Some(text) = text_in(editor, id) {
            layout(editor, &text, None, measure);
        } else if editor
            .scene()
            .get(id)
            .is_some_and(|e| matches!(&e.kind, Kind::Text(t) if t.container.is_none()))
        {
            layout(editor, id, None, measure);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::canvas::draw;
    use crate::settings::CanvasStroke;
    use eco_canvas::Scene;

    /// Every character half its font size wide.
    pub fn mono(line: &str, _: u32, size: f64) -> f64 {
        line.chars().count() as f64 * size / 2.0
    }

    #[test]
    fn wrapping_breaks_words_and_keeps_new_lines_and_spaces() {
        let width = |s: &str| s.chars().count() as f64;
        assert_eq!(wrap("uno dos tres", 7.0, width), "uno dos\ntres");
        assert_eq!(wrap("a  b\n\nc", 10.0, width), "a  b\n\nc");
        assert_eq!(wrap("abcdefgh", 3.0, width), "abc\ndef\ngh");
        assert_eq!(wrap("ñandú ya", 5.0, width), "ñandú\nya");
        assert_eq!(wrap("", 5.0, width), "");
        assert_eq!(wrap("x\n", 5.0, width), "x\n");
    }

    fn with_text(tool: crate::canvas::tool::Tool, typed: &str) -> (Editor, ElementId) {
        let mut editor = Editor::new(Scene::new(), 1);
        let rect = Rect {
            x: 10.0,
            y: 20.0,
            w: 100.0,
            h: 40.0,
        };
        let shape = draw::shape(tool, "s".into(), rect, CanvasStroke::Clean, 1);
        let text = draw::text(
            "t".into(),
            [0.0, 0.0],
            Some("s".into()),
            CanvasStroke::Clean,
            2,
        );
        editor.apply(Command::Add(vec![shape, text])).unwrap();
        layout(&mut editor, &"t".into(), Some(typed), &mono);
        (editor, "s".into())
    }

    #[test]
    fn a_shape_grows_until_its_text_fits_and_stays_centred() {
        use crate::canvas::tool::Tool;
        for tool in [Tool::Rectangle, Tool::Ellipse, Tool::Diamond] {
            let (editor, id) =
                with_text(tool, "una frase que no cabe en una sola línea de la figura");
            let shape = editor.scene().get(&id).unwrap();
            let text = editor.scene().get(&"t".into()).unwrap();
            let r = shape.local_bounds();
            let room = usable(&shape.kind, r.w, r.h);
            assert!(text.rect.w <= room[0] && text.rect.h <= room[1], "{tool:?}");
            assert!(r.h > 40.0 && (r.x, r.y) == (10.0, 20.0));
            let (a, b) = (shape.center(), text.center());
            assert!((a[0] - b[0]).abs() < 1.0 && (a[1] - b[1]).abs() < 1.0);
            let Kind::Text(t) = &text.kind else {
                panic!("not a text");
            };
            assert!(t.text.contains('\n') && !t.original.contains('\n'));
        }
    }

    #[test]
    fn short_text_leaves_the_shape_alone() {
        let (editor, id) = with_text(crate::canvas::tool::Tool::Rectangle, "sí");
        let r = editor.scene().get(&id).unwrap().local_bounds();
        assert_eq!((r.w, r.h), (100.0, 40.0));
        assert_eq!(text_in(&editor, &id), Some("t".into()));
    }
}
