//! Which shape an arrow end would attach to, and the points of lines and arrows.

use eco_canvas::{Element, ElementId, Kind, Point, Scene};

use super::select::{contains, rotate};

/// How close on screen an end must be to a shape to attach to it.
const SNAP_PX: f64 = 14.0;

fn bindable(element: &Element) -> bool {
    match &element.kind {
        Kind::Rectangle | Kind::Diamond | Kind::Ellipse | Kind::Image(_) | Kind::Unknown => true,
        Kind::Text(t) => t.container.is_none(),
        _ => false,
    }
}

/// The topmost shape an end dropped at `at` attaches to: inside it or near its border.
pub fn target(scene: &Scene, at: Point, zoom: f64, skip: &[ElementId]) -> Option<ElementId> {
    let grow = SNAP_PX / zoom;
    scene
        .elements()
        .iter()
        .rev()
        .find(|e| !e.locked && bindable(e) && !skip.contains(&e.id) && contains(e, at, grow))
        .map(|e| e.id.clone())
}

/// The topmost shape that can hold a text and has `at` inside, filled or not; or the arrow or
/// line passing by it.
pub fn holder(scene: &Scene, at: Point, zoom: f64) -> Option<ElementId> {
    let hit = scene.hit(at, 6.0 / zoom).and_then(|id| scene.get(id));
    if let Some(e) = hit {
        if matches!(e.kind, Kind::Text(_) | Kind::Arrow(_)) {
            return Some(e.id.clone());
        }
    }
    scene
        .elements()
        .iter()
        .rev()
        .find(|e| {
            matches!(e.kind, Kind::Rectangle | Kind::Diamond | Kind::Ellipse)
                && contains(e, at, 0.0)
        })
        .map(|e| e.id.clone())
}

/// The points of an element with `world` as point `index`, inserted before it if `insert`; in the
/// coordinates `Command::SetPoints` takes.
pub fn moved(element: &Element, index: usize, insert: bool, world: Point) -> Vec<Point> {
    let mut points = element.kind.points().unwrap_or_default().to_vec();
    let p = rotate(world, element.center(), -element.angle);
    let local = [p[0] - element.rect.x, p[1] - element.rect.y];
    if insert {
        points.insert(index.min(points.len()), local);
    } else if let Some(point) = points.get_mut(index) {
        *point = local;
    }
    points
}

/// Right angled points from `a` to `b`, leaving along the longer axis.
pub fn orthogonal(a: eco_canvas::Point, b: eco_canvas::Point) -> Vec<eco_canvas::Point> {
    let [dx, dy] = [b[0] - a[0], b[1] - a[1]];
    if dx.abs() < 1.0 || dy.abs() < 1.0 {
        return vec![a, b];
    }
    if dx.abs() >= dy.abs() {
        let x = a[0] + dx / 2.0;
        vec![a, [x, a[1]], [x, b[1]], b]
    } else {
        let y = a[1] + dy / 2.0;
        vec![a, [a[0], y], [b[0], y], b]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::{draw, tool::Tool};
    use crate::settings::CanvasStroke;
    use eco_canvas::{Command, Editor, Rect};

    #[test]
    fn ends_attach_inside_or_near_shapes_only() {
        let mut editor = Editor::new(Scene::new(), 1);
        let rect = Rect {
            x: 0.0,
            y: 0.0,
            w: 100.0,
            h: 100.0,
        };
        let shape = draw::shape(Tool::Ellipse, "e".into(), rect, CanvasStroke::Clean, 1);
        editor.apply(Command::Add(vec![shape])).unwrap();
        let scene = editor.scene();
        let at = |p, zoom| target(scene, p, zoom, &[]);
        assert!(at([50.0, 50.0], 1.0).is_some());
        assert!(at([110.0, 50.0], 1.0).is_some());
        assert!(at([120.0, 50.0], 1.0).is_none());
        // Screen distance: farther in world units when zoomed out.
        assert!(at([120.0, 50.0], 0.5).is_some());
        // The corner of its box is not part of an ellipse.
        assert!(at([2.0, 2.0], 1.0).is_none());
        assert!(target(scene, [50.0, 50.0], 1.0, &["e".into()]).is_none());
        // A text goes into a transparent shape clicked in the middle.
        assert_eq!(holder(scene, [50.0, 50.0], 1.0), Some("e".into()));
    }

    #[test]
    fn points_are_moved_and_inserted_in_the_rotated_frame() {
        let mut line = draw::path(
            Tool::Line,
            "l".into(),
            &[[10.0, 0.0], [110.0, 0.0]],
            CanvasStroke::Clean,
            1,
        );
        assert_eq!(
            moved(&line, 1, false, [60.0, 40.0]),
            [[0.0, 0.0], [50.0, 40.0]]
        );
        assert_eq!(
            moved(&line, 1, true, [60.0, 40.0]),
            [[0.0, 0.0], [50.0, 40.0], [100.0, 0.0]]
        );
        line.angle = std::f64::consts::PI;
        let p = moved(&line, 1, false, [10.0, 0.0])[1];
        assert!((p[0] - 100.0).abs() < 1e-9 && p[1].abs() < 1e-9);
    }
}
