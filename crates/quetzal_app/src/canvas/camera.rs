//! Where the view is over the board. Screen points are relative to the canvas element.

use eco_canvas::{Point, Rect};

pub const MIN_ZOOM: f64 = 0.1;
pub const MAX_ZOOM: f64 = 30.0;
/// Free space around the board in "Ver todo".
const PADDING: f64 = 48.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// The world point at the top left corner of the view.
    pub x: f64,
    pub y: f64,
    pub zoom: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            zoom: 1.0,
        }
    }
}

impl Camera {
    pub fn to_screen(self, p: Point) -> [f32; 2] {
        [
            ((p[0] - self.x) * self.zoom) as f32,
            ((p[1] - self.y) * self.zoom) as f32,
        ]
    }

    pub fn to_world(self, p: [f32; 2]) -> Point {
        [
            self.x + f64::from(p[0]) / self.zoom,
            self.y + f64::from(p[1]) / self.zoom,
        ]
    }

    /// Sets the zoom keeping the world point under `anchor` where it is.
    pub fn set_zoom_at(&mut self, anchor: [f32; 2], zoom: f64) {
        let fixed = self.to_world(anchor);
        self.zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        self.x = fixed[0] - f64::from(anchor[0]) / self.zoom;
        self.y = fixed[1] - f64::from(anchor[1]) / self.zoom;
    }

    pub fn zoom_at(&mut self, anchor: [f32; 2], factor: f64) {
        self.set_zoom_at(anchor, self.zoom * factor);
    }

    /// Moves the content by screen pixels.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        self.x -= f64::from(dx) / self.zoom;
        self.y -= f64::from(dy) / self.zoom;
    }

    /// The world area a view of `size` pixels shows.
    pub fn visible(self, size: [f32; 2]) -> Rect {
        Rect {
            x: self.x,
            y: self.y,
            w: f64::from(size[0]) / self.zoom,
            h: f64::from(size[1]) / self.zoom,
        }
    }

    /// "Ver todo": `bounds` centred, never larger than life. An empty board shows the origin.
    pub fn fit(bounds: Option<Rect>, size: [f32; 2]) -> Camera {
        let (w, h) = (f64::from(size[0]), f64::from(size[1]));
        let b = bounds.unwrap_or_default();
        let room = |view: f64| (view - PADDING * 2.0).max(1.0);
        let zoom = (room(w) / b.w.max(1.0))
            .min(room(h) / b.h.max(1.0))
            .clamp(MIN_ZOOM, 1.0);
        Camera {
            x: b.x + b.w / 2.0 - w / 2.0 / zoom,
            y: b.y + b.h / 2.0 - h / 2.0 / zoom,
            zoom,
        }
    }

    /// The level meshes are built for: the next power of two, as its exponent.
    pub fn bucket(self) -> i8 {
        self.zoom.clamp(MIN_ZOOM, MAX_ZOOM).log2().ceil() as i8
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Point, b: Point) -> bool {
        (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
    }

    #[test]
    fn screen_and_world_are_inverse() {
        let c = Camera {
            x: -40.0,
            y: 10.0,
            zoom: 2.5,
        };
        assert!(near(c.to_world(c.to_screen([7.0, -3.0])), [7.0, -3.0]));
        assert_eq!(c.to_screen([-40.0, 10.0]), [0.0, 0.0]);
    }

    #[test]
    fn zoom_keeps_the_point_under_the_pointer_and_is_clamped() {
        let mut c = Camera::default();
        let anchor = [300.0, 200.0];
        let under = c.to_world(anchor);
        c.zoom_at(anchor, 4.0);
        assert!(near(c.to_world(anchor), under));
        c.zoom_at(anchor, 1e9);
        assert_eq!(c.zoom, MAX_ZOOM);
        c.zoom_at(anchor, 1e-12);
        assert_eq!(c.zoom, MIN_ZOOM);
        assert!(near(c.to_world(anchor), under));
    }

    #[test]
    fn pan_moves_the_content_with_the_pointer() {
        let mut c = Camera {
            zoom: 2.0,
            ..Camera::default()
        };
        let before = c.to_screen([0.0, 0.0]);
        c.pan(30.0, -10.0);
        let after = c.to_screen([0.0, 0.0]);
        assert_eq!([after[0] - before[0], after[1] - before[1]], [30.0, -10.0]);
    }

    #[test]
    fn fit_centres_and_never_enlarges() {
        let bounds = Rect {
            x: 100.0,
            y: 100.0,
            w: 2000.0,
            h: 500.0,
        };
        let c = Camera::fit(Some(bounds), [1096.0, 696.0]);
        assert!((c.zoom - 0.5).abs() < 1e-9);
        assert_eq!(c.to_screen([1100.0, 350.0]), [548.0, 348.0]);
        let small = Rect {
            w: 10.0,
            h: 10.0,
            ..bounds
        };
        assert_eq!(Camera::fit(Some(small), [800.0, 600.0]).zoom, 1.0);
        assert_eq!(
            Camera::fit(None, [800.0, 600.0]).to_screen([0.0, 0.0]),
            [400.0, 300.0]
        );
    }

    #[test]
    fn buckets_are_the_next_power_of_two() {
        let at = |zoom| {
            Camera {
                zoom,
                x: 0.0,
                y: 0.0,
            }
            .bucket()
        };
        assert_eq!(
            (at(1.0), at(1.01), at(2.0), at(0.1), at(30.0)),
            (0, 1, 1, -3, 5)
        );
    }
}
