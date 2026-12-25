//! Turned text as glyph outlines: gpui cannot turn its own. Painted and cached like the
//! drawings, with the fonts the app embeds.

use std::sync::OnceLock;

use eco_canvas::{Element, Kind, Text};
use eco_export::{Font, TextStyle};

use super::colors::Ink;
use super::sketch::{Brush, Part};
use super::text;

/// The hand written font, registered by `main` too.
pub const HAND_FONT: &[u8] = include_bytes!("../../../../assets/fonts/Excalifont-Regular.ttf");

struct Fonts {
    hand: Font,
    ui: Font,
    mono: Font,
}

/// The same fonts for an export.
pub fn font_set() -> Option<eco_export::FontSet> {
    let fonts = fonts()?;
    Some(eco_export::FontSet {
        hand: fonts.hand.clone(),
        ui: fonts.ui.clone(),
        mono: fonts.mono.clone(),
        fallback: vec![fonts.ui.clone()],
    })
}

fn fonts() -> Option<&'static Fonts> {
    static FONTS: OnceLock<Option<Fonts>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            // The order of `mk_theme::fonts::embedded`: the UI regular, then the mono one.
            let mut embedded = mk_theme::fonts::embedded().into_iter();
            let ui = embedded.next()?.into_owned();
            let mono = embedded.nth(2)?.into_owned();
            Some(Fonts {
                hand: Font::new(HAND_FONT).ok()?,
                ui: Font::new(ui).ok()?,
                mono: Font::new(mono).ok()?,
            })
        })
        .as_ref()
}

/// The glyphs of a text in the coordinates of its box, before it is turned.
pub fn parts(element: &Element, words: &Text) -> Vec<Part> {
    let Some(fonts) = fonts() else {
        return Vec::new();
    };
    let main = match words.font_family {
        1 | 5 => &fonts.hand,
        3 | 8 => &fonts.mono,
        _ => &fonts.ui,
    };
    debug_assert!(matches!(element.kind, Kind::Text(_)));
    let b = element.local_bounds();
    let style = TextStyle {
        size: words.font_size,
        line_height: words.line_height,
        align: words.align,
        width: Some(b.w),
    };
    let outline = eco_export::outline(&words.text, &[main, &fonts.ui], &style);
    let top = f64::from(text::block_y(
        words.vertical,
        0.0,
        b.h as f32,
        outline.height as f32,
    ));
    let ops: Vec<_> = outline
        .lines
        .into_iter()
        .map(|line| {
            line.ops
                .into_iter()
                .map(|op| lowered(op, top))
                .collect::<Vec<_>>()
        })
        .filter(|ops| !ops.is_empty())
        .collect();
    vec![Part {
        ink: Ink::Stroke,
        brush: Brush::Fill { even_odd: false },
        ops,
    }]
}

fn lowered(op: eco_sketch::Op, by: f64) -> eco_sketch::Op {
    use eco_sketch::Op;
    let down = |[x, y]: [f64; 2]| [x, y + by];
    match op {
        Op::Move(p) => Op::Move(down(p)),
        Op::Line(p) => Op::Line(down(p)),
        Op::Curve(a, b, p) => Op::Curve(down(a), down(b), down(p)),
        Op::Close => Op::Close,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_canvas::Rect;

    #[test]
    fn every_family_has_outlines_inside_its_box() {
        for family in [2, 5, 8] {
            let words = Text {
                font_family: family,
                ..Text::new("Hola\nmundo")
            };
            let rect = Rect {
                x: 40.0,
                y: 40.0,
                w: 90.0,
                h: 50.0,
            };
            let element = Element::new("t".into(), Kind::Text(words.clone()), rect);
            let parts = parts(&element, &words);
            assert_eq!(parts[0].ops.len(), 2, "{family}");
            let all = parts[0].ops.iter().flatten();
            let inside = all.filter_map(|op| match op {
                eco_sketch::Op::Move(p) => Some(*p),
                _ => None,
            });
            for [x, y] in inside {
                assert!((-5.0..100.0).contains(&x) && (-5.0..60.0).contains(&y));
            }
        }
    }
}
