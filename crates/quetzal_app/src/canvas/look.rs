//! What the board remembers between runs: the style of what is drawn next, the grid and the
//! guides.

use eco_canvas::{Element, FillStyle, Head, Kind, Roundness, StrokeStyle, TextAlign};
use serde::{Deserialize, Serialize};

use super::colors;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CanvasPrefs {
    pub grid: bool,
    /// Smart guides while moving and resizing.
    pub guides: bool,
    pub look: Look,
}

impl Default for CanvasPrefs {
    fn default() -> Self {
        Self {
            grid: false,
            guides: true,
            look: Look::default(),
        }
    }
}

/// How the arrows go from end to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ArrowType {
    Straight,
    #[default]
    Curved,
    Elbow,
}

impl ArrowType {
    pub fn of(element: &Element) -> Option<Self> {
        let Kind::Arrow(line) = &element.kind else {
            return None;
        };
        Some(if line.elbowed {
            Self::Elbow
        } else if element.style.roundness.is_some() {
            Self::Curved
        } else {
            Self::Straight
        })
    }
}

/// The style of new elements, as the file writes it. Limpio / A mano is kept apart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub stroke: String,
    pub background: String,
    pub fill: String,
    pub width: u32,
    pub line: String,
    pub opacity: u32,
    pub round: bool,
    pub arrow: ArrowType,
    pub start_head: String,
    pub end_head: String,
    /// `None` follows Limpio / A mano.
    pub font_family: Option<u32>,
    pub font_size: u32,
    /// `None`: left when free, centred in a shape.
    pub align: Option<String>,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            stroke: "#1e1e1e".into(),
            background: "transparent".into(),
            fill: FillStyle::Solid.as_str().into(),
            width: 2,
            line: StrokeStyle::Solid.as_str().into(),
            opacity: 100,
            round: true,
            arrow: ArrowType::default(),
            start_head: Head::None.as_str().into(),
            end_head: Head::Arrow.as_str().into(),
            font_family: None,
            font_size: 20,
            align: None,
        }
    }
}

fn color<'a>(text: &'a str, other: &'a str) -> &'a str {
    if text == "transparent" || colors::parse(text).is_some() {
        text
    } else {
        other
    }
}

/// Gives a new element the remembered style. What does not apply to its kind is left alone.
pub fn dress(element: &mut Element, look: &Look) {
    let style = &mut element.style;
    style.stroke_color = color(&look.stroke, "#1e1e1e").into();
    style.opacity = f64::from(look.opacity.min(100));
    let width = f64::from(look.width.clamp(1, 16));
    let line = StrokeStyle::from_name(&look.line).unwrap_or_default();
    let fill = FillStyle::from_name(&look.fill).unwrap_or_default();
    let background = color(&look.background, "transparent");
    let round = |kind| look.round.then_some(Roundness { kind, value: None });
    if !matches!(element.kind, Kind::Text(_)) {
        style.stroke_width = width;
        style.stroke_style = line;
    }
    if !matches!(element.kind, Kind::Text(_) | Kind::Arrow(_)) {
        style.background_color = background.into();
        style.fill_style = fill;
    }
    match &mut element.kind {
        Kind::Rectangle => style.roundness = round(3),
        Kind::Diamond | Kind::Line(_) => style.roundness = round(2),
        Kind::Arrow(arrow) => {
            arrow.start_head = Head::from_name(&look.start_head).unwrap_or_default();
            arrow.end_head = Head::from_name(&look.end_head).unwrap_or_default();
            arrow.elbowed = look.arrow == ArrowType::Elbow;
            style.roundness = (look.arrow == ArrowType::Curved).then_some(Roundness {
                kind: 2,
                value: None,
            });
        }
        Kind::Text(text) => {
            text.font_size = f64::from(look.font_size.clamp(4, 400));
            if let Some(family) = look.font_family {
                text.font_family = family;
            }
            // Text in a shape stays centred unless the alignment was chosen.
            if let Some(align) = look.align.as_deref().and_then(TextAlign::from_name) {
                text.align = align;
            }
            // One line, around the same middle.
            let line = text.font_size * text.line_height;
            element.rect.y += (element.rect.h - line) / 2.0;
            element.rect.h = line;
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_canvas::{Linear, Rect};

    #[test]
    fn a_look_dresses_each_kind_with_what_applies() {
        let look = Look {
            background: "#ffc9c9".into(),
            width: 4,
            round: false,
            arrow: ArrowType::Elbow,
            start_head: "dot".into(),
            ..Look::default()
        };
        let element = |kind| Element::new("e".into(), kind, Rect::default());
        let mut shape = element(Kind::Rectangle);
        dress(&mut shape, &look);
        assert_eq!(
            (shape.style.stroke_width, shape.style.roundness),
            (4.0, None)
        );
        assert!(shape.style.is_filled());
        let mut arrow = element(Kind::Arrow(Linear::arrow(vec![[0.0, 0.0], [1.0, 1.0]])));
        dress(&mut arrow, &look);
        assert!(!arrow.style.is_filled());
        assert_eq!(ArrowType::of(&arrow), Some(ArrowType::Elbow));
        let Kind::Arrow(line) = &arrow.kind else {
            panic!("arrow");
        };
        assert_eq!((line.start_head, line.end_head), (Head::Dot, Head::Arrow));
    }

    #[test]
    fn nonsense_in_the_settings_is_not_written_to_a_board() {
        let look = Look {
            stroke: "red; drop".into(),
            width: 999,
            opacity: 5000,
            ..Look::default()
        };
        let mut shape = Element::new("e".into(), Kind::Ellipse, Rect::default());
        dress(&mut shape, &look);
        assert_eq!(shape.style.stroke_color, "#1e1e1e");
        assert_eq!(
            (shape.style.stroke_width, shape.style.opacity),
            (16.0, 100.0)
        );
    }
}
