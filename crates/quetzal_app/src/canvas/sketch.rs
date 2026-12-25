//! An element as paths in its own coordinates: computed once per element, whatever the camera.

use eco_canvas::{Element, Kind, Linear, Point, StrokeStyle};
use eco_sketch::{self as sketch, Drawing, Op};

use super::colors::Ink;
use super::map;
use super::rotated;

/// How a part's paths are painted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Brush {
    Fill { even_odd: bool },
    Stroke { width: f64, dash: Option<[f64; 2]> },
}

#[derive(Debug, Clone)]
pub struct Part {
    pub ink: Ink,
    pub brush: Brush,
    pub ops: Vec<Vec<Op>>,
}

/// Where the local coordinates of an element start, in the scene: the origin of its points, or
/// the top left corner of its box.
pub fn origin(element: &Element) -> Point {
    if element.kind.points().is_some() {
        [element.rect.x, element.rect.y]
    } else {
        let b = element.local_bounds();
        [b.x, b.y]
    }
}

/// The parts of a drawing, in the order they are painted.
fn push(
    parts: &mut Vec<Part>,
    drawing: Drawing,
    element: &Element,
    fill: Ink,
    stroke: StrokeStyle,
) {
    let width = element.style.stroke_width;
    let style = map::stroke(stroke);
    if !drawing.fills.is_empty() {
        parts.push(Part {
            ink: fill,
            brush: Brush::Fill {
                even_odd: drawing.even_odd,
            },
            ops: drawing.fills,
        });
    }
    if !drawing.hatches.is_empty() {
        parts.push(Part {
            ink: Ink::Hatch,
            brush: Brush::Stroke {
                width: width / 2.0,
                dash: None,
            },
            ops: drawing.hatches,
        });
    }
    if !drawing.strokes.is_empty() {
        parts.push(Part {
            ink: Ink::Stroke,
            brush: Brush::Stroke {
                width: style.width(width),
                dash: style.dash(width),
            },
            ops: drawing.strokes,
        });
    }
}

fn arrow(parts: &mut Vec<Part>, element: &Element, line: &Linear) {
    let pen = map::pen(&element.style, element.seed);
    let shaft = map::shaft(line.elbowed, element.style.roundness);
    let body = sketch::arrow(&line.points, shaft, &pen);
    push(
        parts,
        body,
        element,
        Ink::Background,
        element.style.stroke_style,
    );
    for (head, at_end) in [(line.start_head, false), (line.end_head, true)] {
        let Some(head) = map::head(head) else {
            continue;
        };
        let drawing = sketch::arrow_head(&line.points, shaft, head, at_end, &pen);
        let fill = if head.outline() {
            Ink::Canvas
        } else {
            Ink::Stroke
        };
        // Heads are solid, except that a dotted arrow dots the open ones.
        let dotted = element.style.stroke_style == StrokeStyle::Dotted
            && matches!(
                head,
                sketch::Head::Arrow
                    | sketch::Head::Bar
                    | sketch::Head::CrowfootOne
                    | sketch::Head::CrowfootMany
                    | sketch::Head::CrowfootOneOrMany
            );
        let start = parts.len();
        push(parts, drawing, element, fill, StrokeStyle::Solid);
        if dotted {
            let width = element.style.stroke_width;
            for part in &mut parts[start..] {
                if let Brush::Stroke { dash, .. } = &mut part.brush {
                    *dash = sketch::StrokeStyle::Dotted.dash(width - 1.0);
                }
            }
        }
    }
}

/// The paths of an element. Only turned texts have any.
pub fn parts(element: &Element) -> Vec<Part> {
    let style = &element.style;
    let pen = map::pen(style, element.seed);
    let b = element.local_bounds();
    let mut parts = Vec::new();
    let plain = |parts: &mut Vec<Part>, drawing| {
        push(parts, drawing, element, Ink::Background, style.stroke_style);
    };
    match &element.kind {
        Kind::Rectangle => plain(&mut parts, sketch::rectangle(b.w, b.h, &pen)),
        Kind::Diamond => plain(&mut parts, sketch::diamond(b.w, b.h, &pen)),
        Kind::Ellipse => plain(&mut parts, sketch::ellipse(b.w, b.h, &pen)),
        Kind::Line(line) => {
            let curved = style.roundness.is_some();
            plain(&mut parts, sketch::polyline(&line.points, curved, &pen));
        }
        Kind::Arrow(line) => arrow(&mut parts, element, line),
        Kind::Freedraw(stroke) => {
            plain(&mut parts, sketch::freehand_fill(&stroke.points, &pen));
            let pressures = (!stroke.simulate_pressure).then_some(&stroke.pressures[..]);
            let outline = sketch::freehand(&stroke.points, pressures, style.stroke_width, true);
            parts.push(Part {
                ink: Ink::Stroke,
                brush: Brush::Fill { even_odd: false },
                ops: vec![sketch::freehand_path(&outline)],
            });
        }
        Kind::Image(_) | Kind::Unknown => {
            let (w, h) = (b.w, b.h);
            parts.push(Part {
                ink: Ink::Muted,
                brush: Brush::Stroke {
                    width: 1.5,
                    dash: Some([8.0, 6.0]),
                },
                ops: vec![vec![
                    Op::Move([0.0, 0.0]),
                    Op::Line([w, 0.0]),
                    Op::Line([w, h]),
                    Op::Line([0.0, h]),
                    Op::Close,
                ]],
            });
        }
        // Upright text is painted by gpui, which cannot turn it.
        Kind::Text(words) => {
            if element.angle != 0.0 {
                return rotated::parts(element, words);
            }
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_canvas::{Head, Rect};

    fn element(kind: Kind) -> Element {
        let rect = Rect {
            x: 10.0,
            y: 20.0,
            w: 100.0,
            h: 60.0,
        };
        Element::new("e".into(), kind, rect)
    }

    #[test]
    fn fills_hatches_and_strokes_keep_their_order_and_widths() {
        let mut e = element(Kind::Rectangle);
        e.style.background_color = "#ffc9c9".into();
        e.style.fill_style = eco_canvas::FillStyle::Hachure;
        e.style.stroke_style = StrokeStyle::Dashed;
        let parts = parts(&e);
        assert_eq!(parts[0].ink, Ink::Hatch);
        assert_eq!(
            parts[0].brush,
            Brush::Stroke {
                width: 1.0,
                dash: None
            }
        );
        assert_eq!(parts[1].ink, Ink::Stroke);
        assert_eq!(
            parts[1].brush,
            Brush::Stroke {
                width: 2.5,
                dash: Some([8.0, 10.0])
            }
        );
    }

    #[test]
    fn hollow_heads_fill_with_the_canvas() {
        let mut line = Linear::arrow(vec![[0.0, 0.0], [100.0, 0.0]]);
        line.start_head = Head::TriangleOutline;
        line.end_head = Head::Triangle;
        let parts = parts(&element(Kind::Arrow(line)));
        let fills: Vec<Ink> = parts
            .iter()
            .filter(|p| matches!(p.brush, Brush::Fill { .. }))
            .map(|p| p.ink)
            .collect();
        assert_eq!(fills, [Ink::Canvas, Ink::Stroke]);
    }

    #[test]
    fn local_coordinates_start_at_the_points_or_the_box() {
        let line = element(Kind::Line(Linear::line(vec![[0.0, 0.0], [-50.0, 5.0]])));
        assert_eq!(origin(&line), [10.0, 20.0]);
        let mut shape = element(Kind::Ellipse);
        shape.rect.w = -100.0;
        assert_eq!(origin(&shape), [-90.0, 20.0]);
        assert!(parts(&element(Kind::Text(eco_canvas::Text::new("a")))).is_empty());
        assert!(!parts(&element(Kind::Unknown)).is_empty());
    }
}
