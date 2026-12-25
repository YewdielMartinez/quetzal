//! Smart guides and the grid while something is moved or resized. The guides are prepared once
//! per drag; Ctrl held lets go of both.

use eco_canvas::{Edges, ElementId, Guide, Point, Rect, Scene, Snapper};

use super::interact::Env;

/// World units between the lines of the grid, as in Excalidraw.
pub const GRID: f64 = 20.0;
/// How near on screen a guide pulls.
const SNAP_PX: f64 = 6.0;

#[derive(Default)]
pub struct Snapping {
    snapper: Option<Box<Snapper>>,
    pub guides: Vec<Guide>,
}

fn on_grid(v: f64) -> f64 {
    (v / GRID).round() * GRID
}

impl Snapping {
    pub fn clear(&mut self) {
        self.snapper = None;
        self.guides.clear();
    }

    /// `scene` must be as it was before the drag the first time.
    fn snapper(&mut self, scene: &Scene, ids: &[ElementId], env: Env) -> &Snapper {
        self.snapper
            .get_or_insert_with(|| Box::new(Snapper::new(scene, ids, env.visible)))
    }

    /// The offset to move by instead of `by`.
    pub fn moved(
        &mut self,
        scene: &Scene,
        ids: &[ElementId],
        env: Env,
        by: Point,
        free: bool,
    ) -> Point {
        self.guides.clear();
        if free || !(env.grid || env.guides) {
            return by;
        }
        let (zoom, grid) = (env.zoom, env.grid);
        let snapper = self.snapper(scene, ids, env);
        if grid {
            return snapper.grid(by, GRID);
        }
        let snap = snapper.drag(by, SNAP_PX / zoom);
        self.guides = snap.guides;
        snap.offset
    }

    /// Where an unrotated frame being resized to `to` (negative sizes are flips) should go.
    pub fn resized(
        &mut self,
        scene: &Scene,
        ids: &[ElementId],
        env: Env,
        to: Rect,
        handle: (i8, i8),
        free: bool,
    ) -> Rect {
        self.guides.clear();
        if free || !(env.grid || env.guides) {
            return to;
        }
        // The dragged and the fixed edge of each axis.
        let ends = |start: f64, size: f64, side: i8| {
            if side < 0 {
                (start, start + size)
            } else {
                (start + size, start)
            }
        };
        let (x, fixed_x) = ends(to.x, to.w, handle.0);
        let (y, fixed_y) = ends(to.y, to.h, handle.1);
        let (new_x, new_y) = if env.grid {
            (on_grid(x), on_grid(y))
        } else {
            let low = [x < fixed_x, y < fixed_y];
            let edges = Edges {
                left: handle.0 != 0 && low[0],
                right: handle.0 != 0 && !low[0],
                top: handle.1 != 0 && low[1],
                bottom: handle.1 != 0 && !low[1],
            };
            let rect = super::select::between([x, y], [fixed_x, fixed_y]);
            let tolerance = SNAP_PX / env.zoom;
            let snap = self.snapper(scene, ids, env).resize(rect, edges, tolerance);
            let r = snap.rect;
            self.guides = snap.guides;
            (
                if low[0] { r.x } else { r.x + r.w },
                if low[1] { r.y } else { r.y + r.h },
            )
        };
        let axis = |start: f64, size: f64, side: i8, new: f64, fixed: f64| match side {
            0 => (start, size),
            _ if (new - fixed).abs() < 1.0 => (start, size),
            -1 => (new, fixed - new),
            _ => (fixed, new - fixed),
        };
        let (x, w) = axis(to.x, to.w, handle.0, new_x, fixed_x);
        let (y, h) = axis(to.y, to.h, handle.1, new_y, fixed_y);
        Rect { x, y, w, h }
    }
}
