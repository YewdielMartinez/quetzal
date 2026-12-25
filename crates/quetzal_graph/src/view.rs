//! Camera and label math of the graph view (port of Kayro's `engine-math.ts`).

pub const MIN_ZOOM: f32 = 0.05;
pub const MAX_ZOOM: f32 = 6.0;
/// Zoom level at which labels are fully visible.
pub const DEFAULT_TEXT_FADE: f32 = 1.5;

/// Screen position = canvas center + (`x`, `y`) + world position * `k`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub x: f32,
    pub y: f32,
    pub k: f32,
}

/// Opacity of a label at zoom `k`: invisible when zoomed out, fully visible from
/// `text_fade`. Bigger nodes show their label earlier.
pub fn label_opacity(k: f32, text_fade: f32, radius: f32) -> f32 {
    let scale = (radius / 6.0).max(1.0);
    let start = text_fade * 0.55 / scale;
    let end = text_fade / scale;
    ((k - start) / (end - start).max(0.0001)).clamp(0.0, 1.0)
}

/// Zooms by `factor` keeping the screen point (`sx`, `sy`), relative to the
/// canvas center, still.
pub fn zoom_around(camera: Camera, factor: f32, sx: f32, sy: f32) -> Camera {
    let k = (camera.k * factor).clamp(MIN_ZOOM, MAX_ZOOM);
    let applied = k / camera.k;
    Camera {
        k,
        x: sx - (sx - camera.x) * applied,
        y: sy - (sy - camera.y) * applied,
    }
}

/// Camera that frames the points in a viewport, with padding in screen pixels.
pub fn fit_camera(points: &[[f32; 2]], width: f32, height: f32, padding: f32) -> Option<Camera> {
    if points.is_empty() || width <= 0.0 || height <= 0.0 {
        return None;
    }
    let mut min = [f32::INFINITY; 2];
    let mut max = [f32::NEG_INFINITY; 2];
    for point in points {
        for axis in 0..2 {
            min[axis] = min[axis].min(point[axis]);
            max[axis] = max[axis].max(point[axis]);
        }
    }
    let k = ((width - padding * 2.0) / (max[0] - min[0]).max(1.0))
        .min((height - padding * 2.0) / (max[1] - min[1]).max(1.0))
        .clamp(MIN_ZOOM, 1.6);
    Some(Camera {
        k,
        x: -(min[0] + max[0]) / 2.0 * k,
        y: -(min[1] + max[1]) / 2.0 * k,
    })
}

/// Moves `current` a fraction `rate` of the way to `target`, snapping when close.
pub fn approach(current: f32, target: f32, rate: f32) -> f32 {
    if (target - current).abs() < 0.0005 {
        target
    } else {
        current + (target - current) * rate
    }
}
