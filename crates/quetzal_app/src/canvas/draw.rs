//! New elements as the tools draw them: their look, the constraints of Shift and the freehand
//! point list.

use eco_canvas::{
    Element, ElementId, Kind, Linear, Point, Rect, Roundness, Stroke, Text, TextAlign,
    VerticalAlign,
};

use super::select::{between, distance, SNAP_ANGLE};
use super::tool::Tool;
use crate::settings::CanvasStroke;

pub const FONT_SIZE: f64 = 20.0;

/// Where a shape dragged from `from` to `to` goes. `square` (Shift) makes both sides equal and
/// `centred` (Ctrl) grows it from where the drag started.
pub fn drag_box(from: Point, to: Point, square: bool, centred: bool) -> Rect {
    let (mut dx, mut dy) = (to[0] - from[0], to[1] - from[1]);
    if square {
        let side = dx.abs().max(dy.abs());
        (dx, dy) = (side.copysign(dx), side.copysign(dy));
    }
    let start = if centred {
        [from[0] - dx, from[1] - dy]
    } else {
        from
    };
    between(start, [from[0] + dx, from[1] + dy])
}

/// `to` moved onto the nearest multiple of 15 degrees from `from`, keeping the length.
pub fn snap_angle(from: Point, to: Point) -> Point {
    let length = distance(from, to);
    let angle = (to[1] - from[1]).atan2(to[0] - from[0]);
    let angle = (angle / SNAP_ANGLE).round() * SNAP_ANGLE;
    // Exact zeros for straight lines.
    let part = |v: f64| if v.abs() < 1e-9 { 0.0 } else { v };
    [
        from[0] + part(length * angle.cos()),
        from[1] + part(length * angle.sin()),
    ]
}

fn styled(mut element: Element, pen: CanvasStroke, seed: u32) -> Element {
    element.seed = seed;
    element.style.roughness = pen.roughness();
    element
}

/// A rectangle, diamond or ellipse.
pub fn shape(tool: Tool, id: ElementId, rect: Rect, pen: CanvasStroke, seed: u32) -> Element {
    let (kind, round) = match tool {
        Tool::Diamond => (Kind::Diamond, Some(2)),
        Tool::Ellipse => (Kind::Ellipse, None),
        _ => (Kind::Rectangle, Some(3)),
    };
    let mut element = styled(Element::new(id, kind, rect), pen, seed);
    element.style.roundness = round.map(|kind| Roundness { kind, value: None });
    element
}

/// An arrow or line through `points`, given in world coordinates.
pub fn path(tool: Tool, id: ElementId, points: &[Point], pen: CanvasStroke, seed: u32) -> Element {
    let origin = points.first().copied().unwrap_or_default();
    let local = points
        .iter()
        .map(|p| [p[0] - origin[0], p[1] - origin[1]])
        .collect();
    let kind = if tool == Tool::Arrow {
        Kind::Arrow(Linear::arrow(local))
    } else {
        Kind::Line(Linear::line(local))
    };
    let rect = Rect {
        x: origin[0],
        y: origin[1],
        ..Rect::default()
    };
    let mut element = styled(Element::new(id, kind, rect), pen, seed);
    element.style.roundness = Some(Roundness {
        kind: 2,
        value: None,
    });
    element
}

/// A pencil stroke through `points`, given in world coordinates.
pub fn freehand(id: ElementId, points: &[Point], pen: CanvasStroke, seed: u32) -> Element {
    let origin = points.first().copied().unwrap_or_default();
    let stroke = Stroke {
        points: points
            .iter()
            .map(|p| [p[0] - origin[0], p[1] - origin[1]])
            .collect(),
        pressures: Vec::new().into(),
        simulate_pressure: true,
    };
    let rect = Rect {
        x: origin[0],
        y: origin[1],
        ..Rect::default()
    };
    styled(Element::new(id, Kind::Freedraw(stroke), rect), pen, seed)
}

/// An empty text: free at `at` (the middle of its first line) or centred in `container`.
pub fn text(
    id: ElementId,
    at: Point,
    container: Option<ElementId>,
    pen: CanvasStroke,
    seed: u32,
) -> Element {
    let bound = container.is_some();
    let words = Text {
        font_size: FONT_SIZE,
        font_family: pen.font_family(),
        align: if bound {
            TextAlign::Center
        } else {
            TextAlign::Left
        },
        vertical: if bound {
            VerticalAlign::Middle
        } else {
            VerticalAlign::Top
        },
        container,
        ..Text::new("")
    };
    let line = FONT_SIZE * words.line_height;
    let rect = Rect {
        x: at[0],
        y: at[1] - line / 2.0,
        w: 0.0,
        h: line,
    };
    styled(Element::new(id, Kind::Text(words), rect), pen, seed)
}

/// Drops the points of a stroke that lie within `tolerance` of the line through their neighbours
/// (Ramer, Douglas and Peucker).
pub fn simplify(points: &[Point], tolerance: f64) -> Vec<Point> {
    let n = points.len();
    if n < 3 {
        return points.to_vec();
    }
    let mut keep = vec![false; n];
    (keep[0], keep[n - 1]) = (true, true);
    let mut spans = vec![(0, n - 1)];
    while let Some((a, b)) = spans.pop() {
        let (p, q) = (points[a], points[b]);
        let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
        let length = dx * dx + dy * dy;
        let off = |i: usize| {
            let r = points[i];
            let t = if length > 0.0 {
                (((r[0] - p[0]) * dx + (r[1] - p[1]) * dy) / length).clamp(0.0, 1.0)
            } else {
                0.0
            };
            distance(r, [p[0] + dx * t, p[1] + dy * t])
        };
        let far = (a + 1..b)
            .map(|i| (i, off(i)))
            .max_by(|x, y| x.1.total_cmp(&y.1));
        if let Some((i, d)) = far.filter(|(_, d)| *d > tolerance) {
            debug_assert!(d > 0.0);
            keep[i] = true;
            spans.push((a, i));
            spans.push((i, b));
        }
    }
    points
        .iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(*p))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_square_and_from_the_middle() {
        let r = drag_box([10.0, 10.0], [-30.0, 20.0], false, false);
        assert_eq!((r.x, r.y, r.w, r.h), (-30.0, 10.0, 40.0, 10.0));
        let r = drag_box([0.0, 0.0], [-30.0, 10.0], true, false);
        assert_eq!((r.x, r.y, r.w, r.h), (-30.0, 0.0, 30.0, 30.0));
        let r = drag_box([0.0, 0.0], [20.0, 10.0], false, true);
        assert_eq!((r.x, r.y, r.w, r.h), (-20.0, -10.0, 40.0, 20.0));
    }

    #[test]
    fn angles_snap_and_straight_is_exact() {
        assert_eq!(snap_angle([0.0, 0.0], [100.0, 3.0])[1], 0.0);
        let p = snap_angle([0.0, 0.0], [100.0, 95.0]);
        assert!((p[0] - p[1]).abs() < 1e-9);
    }

    #[test]
    fn redundant_points_go_and_corners_stay() {
        let mut line: Vec<Point> = (0..=100).map(|i| [f64::from(i), 0.0]).collect();
        line.extend((1..=100).map(|i| [100.0, f64::from(i)]));
        assert_eq!(
            simplify(&line, 0.5),
            [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]]
        );
    }

    #[test]
    fn clean_is_smooth_and_pencil_simulates_pressure() {
        let r = shape(
            Tool::Rectangle,
            "a".into(),
            Rect::default(),
            CanvasStroke::Clean,
            7,
        );
        assert_eq!((r.style.roughness, r.seed), (0.0, 7));
        let s = freehand("b".into(), &[[5.0, 5.0], [9.0, 8.0]], CanvasStroke::Hand, 1);
        assert_eq!(s.to_value()["simulatePressure"], true);
        assert_eq!((s.rect.x, s.rect.w, s.style.roughness), (5.0, 4.0, 1.0));
    }
}
