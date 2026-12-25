//! The selection box and its handles: where they are, which one is under the pointer, and the
//! maths of resizing and rotating. World coordinates throughout; sizes given in screen pixels are
//! divided by the zoom, so handles look the same at any zoom.

use std::f64::consts::{FRAC_PI_4, TAU};

use eco_canvas::{Element, ElementId, Kind, Point, Rect, Scene};

/// Space between an element and its outline.
pub const PAD_PX: f64 = 4.0;
/// From the outline to the rotation handle.
pub const ROTATE_PX: f64 = 22.0;
/// How far from the middle of a handle it can be grabbed.
pub const GRAB_PX: f64 = 8.0;
/// Under this size on screen the handles in the middle of the sides are left out.
const EDGE_PX: f64 = 28.0;
/// A segment shorter than this on screen offers no point in its middle.
const MIDDLE_PX: f64 = 32.0;
/// Angles snap to this with Shift.
pub const SNAP_ANGLE: f64 = std::f64::consts::PI / 12.0;

pub fn rotate(p: Point, center: Point, angle: f64) -> Point {
    if angle == 0.0 {
        return p;
    }
    let (sin, cos) = angle.sin_cos();
    let (x, y) = (p[0] - center[0], p[1] - center[1]);
    [center[0] + x * cos - y * sin, center[1] + x * sin + y * cos]
}

pub fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub fn center(r: Rect) -> Point {
    [r.x + r.w / 2.0, r.y + r.h / 2.0]
}

/// The box from two opposite corners.
pub fn between(a: Point, b: Point) -> Rect {
    Rect {
        x: a[0].min(b[0]),
        y: a[1].min(b[1]),
        w: (a[0] - b[0]).abs(),
        h: (a[1] - b[1]).abs(),
    }
}

/// Whether `at` is inside the outline of a box shaped element grown by `grow`.
pub fn contains(element: &Element, at: Point, grow: f64) -> bool {
    let r = element.local_bounds();
    let c = center(r);
    let p = rotate(at, c, -element.angle);
    let (dx, dy) = ((p[0] - c[0]).abs(), (p[1] - c[1]).abs());
    let (hw, hh) = (r.w / 2.0 + grow, r.h / 2.0 + grow);
    if hw <= 0.0 || hh <= 0.0 {
        return false;
    }
    match element.kind {
        Kind::Ellipse => (dx / hw).powi(2) + (dy / hh).powi(2) <= 1.0,
        Kind::Diamond => dx / hw + dy / hh <= 1.0,
        _ => dx <= hw && dy <= hh,
    }
}

/// The box around a selection: of one element, turned with it; of several, straight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub rect: Rect,
    pub angle: f64,
}

impl Frame {
    /// A point given relative to the unrotated box, in world coordinates.
    pub fn world(&self, p: Point) -> Point {
        rotate(p, center(self.rect), self.angle)
    }

    pub fn local(&self, p: Point) -> Point {
        rotate(p, center(self.rect), -self.angle)
    }

    /// The corners of the outline, `pad` outside the box.
    pub fn corners(&self, pad: f64) -> [Point; 4] {
        let r = self.rect;
        let (x0, y0) = (r.x - pad, r.y - pad);
        let (x1, y1) = (r.x + r.w + pad, r.y + r.h + pad);
        [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|p| self.world(p))
    }

    pub fn contains(&self, at: Point, pad: f64) -> bool {
        let p = self.local(at);
        let r = self.rect;
        p[0] >= r.x - pad && p[0] <= r.x + r.w + pad && p[1] >= r.y - pad && p[1] <= r.y + r.h + pad
    }
}

pub fn frame(scene: &Scene, ids: &[ElementId]) -> Option<Frame> {
    if let [id] = ids {
        let e = scene.get(id)?;
        return Some(Frame {
            rect: e.local_bounds(),
            angle: e.angle,
        });
    }
    let rect = ids
        .iter()
        .filter_map(|id| scene.get(id))
        .map(|e| e.aabb())
        .reduce(|a, b| {
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            Rect {
                x,
                y,
                w: (a.x + a.w).max(b.x + b.w) - x,
                h: (a.y + a.h).max(b.y + b.h) - y,
            }
        })?;
    Some(Frame { rect, angle: 0.0 })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    /// The side or corner dragged: -1, 0 or 1 on each axis.
    Size(i8, i8),
    Rotate,
    /// Point `i` of a line or arrow.
    Point(usize),
    /// The middle of the segment after point `i`; dragging it adds a point.
    Middle(usize),
}

/// The one line or arrow selected, which is edited by its points.
pub fn linear<'a>(scene: &'a Scene, ids: &[ElementId]) -> Option<&'a Element> {
    let [id] = ids else {
        return None;
    };
    let e = scene.get(id)?;
    matches!(&e.kind, Kind::Line(l) | Kind::Arrow(l) if l.points.len() >= 2).then_some(e)
}

/// The handles of a selection. Locked elements have none, nor do those nothing can resize.
pub fn handles(scene: &Scene, ids: &[ElementId], zoom: f64) -> Vec<(Handle, Point)> {
    let editable = ids
        .iter()
        .filter_map(|id| scene.get(id))
        .filter(|e| !e.locked && e.kind != Kind::Unknown)
        .count();
    if editable == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    if let Some(e) = linear(scene, ids) {
        let (Kind::Line(l) | Kind::Arrow(l)) = &e.kind else {
            return out;
        };
        let points: Vec<Point> = (0..l.points.len())
            .filter_map(|i| e.global_point(i))
            .collect();
        for (i, &p) in points.iter().enumerate() {
            // The bends of an elbow arrow are computed, not dragged.
            if !l.elbowed || i == 0 || i + 1 == points.len() {
                out.push((Handle::Point(i), p));
            }
        }
        if !l.elbowed {
            for (i, pair) in points.windows(2).enumerate() {
                if distance(pair[0], pair[1]) * zoom >= MIDDLE_PX {
                    let middle = [
                        (pair[0][0] + pair[1][0]) / 2.0,
                        (pair[0][1] + pair[1][1]) / 2.0,
                    ];
                    out.push((Handle::Middle(i), middle));
                }
            }
        }
        return out;
    }
    let Some(frame) = frame(scene, ids) else {
        return out;
    };
    // Images cannot be shown turned, so alone they are not turned.
    let single = match ids {
        [id] => scene.get(id).map(|e| &e.kind),
        _ => None,
    };
    let text = matches!(single, Some(Kind::Text(_)));
    let upright = matches!(single, Some(Kind::Image(_)));
    let pad = PAD_PX / zoom;
    let r = frame.rect;
    let c = center(r);
    for (dx, dy) in [
        (-1, -1),
        (1, -1),
        (1, 1),
        (-1, 1),
        (0, -1),
        (1, 0),
        (0, 1),
        (-1, 0),
    ] {
        // Text keeps its proportions: corners only.
        let side = dx == 0 || dy == 0;
        let room = if dx == 0 { r.w } else { r.h };
        if side && (text || room * zoom < EDGE_PX) {
            continue;
        }
        let p = [
            c[0] + f64::from(dx) * (r.w / 2.0 + pad),
            c[1] + f64::from(dy) * (r.h / 2.0 + pad),
        ];
        out.push((Handle::Size(dx, dy), frame.world(p)));
    }
    if !upright {
        let top = [c[0], r.y - pad - ROTATE_PX / zoom];
        out.push((Handle::Rotate, frame.world(top)));
    }
    out
}

/// The nearest handle within reach of `at`; points win over the middles of segments.
pub fn handle_at(scene: &Scene, ids: &[ElementId], at: Point, zoom: f64) -> Option<Handle> {
    let reach = GRAB_PX / zoom;
    handles(scene, ids, zoom)
        .into_iter()
        .map(|(h, p)| (h, distance(p, at)))
        .filter(|(_, d)| *d <= reach)
        .min_by(|a, b| {
            let rank = |h: &Handle| u8::from(matches!(h, Handle::Middle(_)));
            rank(&a.0).cmp(&rank(&b.0)).then(a.1.total_cmp(&b.1))
        })
        .map(|(h, _)| h)
}

/// Which of the four cursor directions a size handle pulls: 0 ↔, 1 ⤡, 2 ↕, 3 ⤢.
pub fn direction(handle: (i8, i8), angle: f64) -> u8 {
    let base = f64::from(handle.1).atan2(f64::from(handle.0));
    let turned = (base + angle).rem_euclid(TAU);
    ((turned / FRAC_PI_4).round() as u8) % 4
}

/// The result of dragging a size handle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Resized {
    /// Where the frame goes, for `Command::Resize` from `Frame::rect`; negative sizes are flips.
    pub to: Rect,
    /// Flipped on one axis only, which turns a rotated element's angle around.
    pub mirrored: bool,
}

/// `grab` is where the handle was taken and `at` where the pointer is now. The opposite side or
/// corner stays where it is, rotated or not. `keep` keeps the proportions.
pub fn resize(frame: Frame, handle: (i8, i8), grab: Point, at: Point, keep: bool) -> Resized {
    let r = frame.rect;
    let c = center(r);
    let (hx, hy) = (f64::from(handle.0), f64::from(handle.1));
    let from = frame.local(grab);
    let to = frame.local(at);
    let anchor = [c[0] - hx * r.w / 2.0, c[1] - hy * r.h / 2.0];
    // Signed size along each dragged axis; positive is not flipped.
    let dragged = |axis: usize, h: f64, size: f64| {
        if h == 0.0 || size == 0.0 {
            return size;
        }
        let new = size + (to[axis] - from[axis]) * h;
        // Never thinner than a unit: nothing could be scaled back from zero.
        if new.abs() < 1.0 {
            1.0_f64.copysign(new)
        } else {
            new
        }
    };
    let mut w = dragged(0, hx, r.w);
    let mut h = dragged(1, hy, r.h);
    if keep && r.w > 0.0 && r.h > 0.0 {
        let (sx, sy) = (w / r.w, h / r.h);
        let s = match (handle.0, handle.1) {
            (0, _) => sy.abs(),
            (_, 0) => sx.abs(),
            _ => sx.abs().max(sy.abs()),
        };
        w = r.w * s.copysign(if hx == 0.0 { 1.0 } else { sx });
        h = r.h * s.copysign(if hy == 0.0 { 1.0 } else { sy });
    }
    let middle = [
        if hx == 0.0 {
            c[0]
        } else {
            anchor[0] + hx * w / 2.0
        },
        if hy == 0.0 {
            c[1]
        } else {
            anchor[1] + hy * h / 2.0
        },
    ];
    // The new box turns around its own middle, which was placed by the old one.
    let middle = frame.world(middle);
    Resized {
        to: Rect {
            x: middle[0] - w / 2.0,
            y: middle[1] - h / 2.0,
            w,
            h,
        },
        mirrored: (w < 0.0) != (h < 0.0),
    }
}

/// How much to turn so the pointer's move from `grab` to `at` is followed. `base` is the angle
/// the selection has (0 for several), used to snap to whole steps.
pub fn turn(pivot: Point, grab: Point, at: Point, base: f64, snap: bool) -> f64 {
    let angle = |p: Point| (p[1] - pivot[1]).atan2(p[0] - pivot[0]);
    let by = angle(at) - angle(grab);
    if !snap {
        return by;
    }
    ((base + by) / SNAP_ANGLE).round() * SNAP_ANGLE - base
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_canvas::{Command, Editor};

    fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    fn near(a: Point, b: Point) -> bool {
        distance(a, b) < 1e-6
    }

    fn corner(r: Rect, angle: f64, dx: f64, dy: f64) -> Point {
        let c = center(r);
        rotate([c[0] + dx * r.w / 2.0, c[1] + dy * r.h / 2.0], c, angle)
    }

    #[test]
    fn the_opposite_corner_stays_put_rotated_or_not() {
        for angle in [0.0, 0.7, 3.0] {
            let frame = Frame {
                rect: rect(10.0, 20.0, 100.0, 50.0),
                angle,
            };
            let grab = frame.world([110.0, 70.0]);
            let at = frame.world([160.0, 100.0]);
            let sized = resize(frame, (1, 1), grab, at, false);
            assert!((sized.to.w - 150.0).abs() < 1e-9 && (sized.to.h - 80.0).abs() < 1e-9);
            assert!(near(
                corner(sized.to, angle, -1.0, -1.0),
                corner(frame.rect, angle, -1.0, -1.0)
            ));
            assert!(near(corner(sized.to, angle, 1.0, 1.0), at));
        }
    }

    #[test]
    fn past_the_opposite_side_it_flips_and_is_never_empty() {
        let frame = Frame {
            rect: rect(0.0, 0.0, 100.0, 50.0),
            angle: 0.0,
        };
        let sized = resize(frame, (1, 0), [100.0, 25.0], [-40.0, 25.0], false);
        assert_eq!(
            (sized.to.w, sized.to.h, sized.mirrored),
            (-40.0, 50.0, true)
        );
        // The left side is still at 0: the box now goes from -40 to 0.
        assert_eq!(sized.to.x, 0.0);
        let flat = resize(frame, (1, 0), [100.0, 25.0], [0.0, 25.0], false);
        assert_eq!(flat.to.w.abs(), 1.0);
    }

    #[test]
    fn keeping_proportions_follows_the_larger_pull() {
        let frame = Frame {
            rect: rect(0.0, 0.0, 100.0, 50.0),
            angle: 0.0,
        };
        let sized = resize(frame, (1, 1), [100.0, 50.0], [300.0, 60.0], true);
        assert_eq!((sized.to.w, sized.to.h), (300.0, 150.0));
        let side = resize(frame, (0, 1), [50.0, 50.0], [50.0, 100.0], true);
        assert_eq!((side.to.w, side.to.h), (200.0, 100.0));
        assert_eq!(center(side.to)[0], 50.0);
    }

    #[test]
    fn turning_snaps_to_fifteen_degrees() {
        let by = turn([0.0, 0.0], [10.0, 0.0], [10.0, 2.0], 0.0, false);
        assert!((by - (0.2_f64).atan()).abs() < 1e-9);
        let snapped = turn([0.0, 0.0], [10.0, 0.0], [10.0, 2.0], 0.1, true);
        assert!(((snapped + 0.1) / SNAP_ANGLE - 1.0).abs() < 1e-9);
    }

    #[test]
    fn handles_keep_their_screen_size_and_points_replace_them_on_lines() {
        let mut editor = Editor::new(Scene::new(), 1);
        let shape = Element::new("r".into(), Kind::Rectangle, rect(0.0, 0.0, 100.0, 60.0));
        let line = Element::new(
            "l".into(),
            Kind::Line(eco_canvas::Linear::line(vec![[0.0, 0.0], [100.0, 0.0]])),
            rect(0.0, 200.0, 0.0, 0.0),
        );
        editor.apply(Command::Add(vec![shape, line])).unwrap();
        let scene = editor.scene();
        let shape = [ElementId::from("r")];
        for zoom in [0.5, 1.0, 4.0] {
            let at = [100.0 + PAD_PX / zoom + 6.0 / zoom, 60.0 + PAD_PX / zoom];
            assert_eq!(handle_at(scene, &shape, at, zoom), Some(Handle::Size(1, 1)));
            let top = [50.0, -(PAD_PX + ROTATE_PX) / zoom];
            assert_eq!(handle_at(scene, &shape, top, zoom), Some(Handle::Rotate));
        }
        // Small on screen: corners only.
        assert_eq!(handles(scene, &shape, 0.1).len(), 5);
        let line = [ElementId::from("l")];
        let kinds: Vec<Handle> = handles(scene, &line, 1.0).iter().map(|h| h.0).collect();
        assert_eq!(
            kinds,
            [Handle::Point(0), Handle::Point(1), Handle::Middle(0)]
        );
        assert_eq!(
            handle_at(scene, &line, [52.0, 201.0], 1.0),
            Some(Handle::Middle(0))
        );
    }

    #[test]
    fn cursor_directions_turn_with_the_element() {
        assert_eq!(direction((1, 0), 0.0), 0);
        assert_eq!(direction((1, 1), 0.0), 1);
        assert_eq!(direction((0, -1), 0.0), 2);
        assert_eq!(direction((1, -1), 0.0), 3);
        assert_eq!(direction((1, 0), FRAC_PI_4), 1);
    }
}
