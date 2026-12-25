//! Paths to triangles, for one zoom level. gpui's own paths cannot be moved or scaled once built
//! and are limited to 65 535 vertices, so the triangles are kept here and placed every frame.

use std::f64::consts::TAU;

use eco_canvas::{Element, Kind, Point};
use eco_sketch::Op;
use lyon::algorithms::measure::{PathMeasurements, SampleType};
use lyon::math::point;
use lyon::path::Path;
use lyon::tessellation::{
    BuffersBuilder, FillOptions, FillRule, FillTessellator, FillVertex, LineCap, LineJoin,
    StrokeOptions, StrokeTessellator, StrokeVertex, VertexBuffers,
};

use super::colors::Ink;
use super::sketch::{self, Brush, Part};

/// Under this size on screen an element is a dot.
const DOT_PX: f64 = 2.5;
/// Under this size on screen the hand drawn detail cannot be seen: a plain outline is built.
const SMALL_PX: f64 = 40.0;
/// Small elements are only simplified zoomed out this far: at full size they keep their looks.
const SMALL_ZOOM: f64 = 0.5;
/// Lines never get thinner than this on screen.
const HAIRLINE_PX: f64 = 0.75;
/// Dashes shorter than this on screen merge into a line.
const MIN_DASH_PX: f64 = 3.0;
const MAX_DASHES: f32 = 20_000.0;
const LIMIT: f64 = 1e7;

/// Triangle corners, three by three, relative to [`sketch::origin`] in world units with the
/// element's rotation applied. Consecutive parts of one ink are one layer.
#[derive(Debug, Default)]
pub struct Mesh {
    pub layers: Vec<(Ink, Vec<[f32; 2]>)>,
}

impl Mesh {
    fn layer(&mut self, ink: Ink) -> &mut Vec<[f32; 2]> {
        if self.layers.last().is_none_or(|(last, _)| *last != ink) {
            self.layers.push((ink, Vec::new()));
        }
        let last = self.layers.len() - 1;
        &mut self.layers[last].1
    }
}

fn safe(p: Point) -> lyon::math::Point {
    let [x, y] = p.map(|v| {
        if v.is_finite() {
            v.clamp(-LIMIT, LIMIT) as f32
        } else {
            0.0
        }
    });
    point(x, y)
}

fn path(subpaths: &[Vec<Op>]) -> Path {
    let mut builder = Path::builder();
    for ops in subpaths {
        let mut open: Option<lyon::math::Point> = None;
        for op in ops {
            match *op {
                Op::Move(p) => {
                    if open.is_some() {
                        builder.end(false);
                    }
                    builder.begin(safe(p));
                    open = Some(safe(p));
                }
                Op::Line(p) => {
                    if open.is_some() {
                        builder.line_to(safe(p));
                    }
                }
                Op::Curve(a, b, p) => {
                    if open.is_some() {
                        builder.cubic_bezier_to(safe(a), safe(b), safe(p));
                    }
                }
                Op::Close => {
                    if open.take().is_some() {
                        builder.end(true);
                    }
                }
            }
        }
        if open.is_some() {
            builder.end(false);
        }
    }
    builder.build()
}

fn dashed(path: &Path, [on, off]: [f64; 2], tolerance: f32) -> Option<Path> {
    let (on, off) = (on as f32, off as f32);
    let measures = PathMeasurements::from_path(path, tolerance);
    let mut sampler = measures.create_sampler(path, SampleType::Distance);
    let length = sampler.length();
    let period = on + off;
    if !(period > 0.0 && length > 0.0) || length / period > MAX_DASHES {
        return None;
    }
    let mut builder = Path::builder();
    let mut at = 0.0;
    while at < length {
        sampler.split_range(at..(at + on).min(length), &mut builder);
        at += period;
    }
    Some(builder.build())
}

struct Tessellator {
    zoom: f64,
    stroke: StrokeTessellator,
    fill: FillTessellator,
    buffers: VertexBuffers<[f32; 2], u32>,
}

impl Tessellator {
    fn tolerance(&self) -> f32 {
        (0.25 / self.zoom) as f32
    }

    fn drain(&mut self, into: &mut Vec<[f32; 2]>) {
        let vertices = &self.buffers.vertices;
        into.extend(
            self.buffers
                .indices
                .iter()
                .filter_map(|&i| vertices.get(i as usize).copied()),
        );
        self.buffers.vertices.clear();
        self.buffers.indices.clear();
    }

    fn fill(&mut self, path: &Path, even_odd: bool, into: &mut Vec<[f32; 2]>) {
        let rule = if even_odd {
            FillRule::EvenOdd
        } else {
            FillRule::NonZero
        };
        let options = FillOptions::default()
            .with_fill_rule(rule)
            .with_tolerance(self.tolerance());
        let done = self.fill.tessellate_path(
            path,
            &options,
            &mut BuffersBuilder::new(&mut self.buffers, |v: FillVertex| v.position().to_array()),
        );
        // A shape that cannot be triangulated is left unfilled.
        if done.is_ok() {
            self.drain(into);
        }
        self.buffers.vertices.clear();
        self.buffers.indices.clear();
    }

    fn stroke(
        &mut self,
        path: &Path,
        width: f64,
        dash: Option<[f64; 2]>,
        round: bool,
        into: &mut Vec<[f32; 2]>,
    ) {
        let (cap, join) = if round {
            (LineCap::Round, LineJoin::Round)
        } else {
            (LineCap::Butt, LineJoin::Miter)
        };
        let options = StrokeOptions::default()
            .with_line_width(width.max(HAIRLINE_PX / self.zoom).min(LIMIT) as f32)
            .with_line_cap(cap)
            .with_line_join(join)
            .with_tolerance(self.tolerance());
        let dashes = dash
            .filter(|[on, off]| (on + off) * self.zoom >= MIN_DASH_PX)
            .and_then(|d| dashed(path, d, self.tolerance()));
        let done = self.stroke.tessellate_path(
            dashes.as_ref().unwrap_or(path),
            &options,
            &mut BuffersBuilder::new(&mut self.buffers, |v: StrokeVertex| v.position().to_array()),
        );
        if done.is_ok() {
            self.drain(into);
        }
        self.buffers.vertices.clear();
        self.buffers.indices.clear();
    }
}

/// The outline of a shape too small to show how it was drawn.
fn outline(element: &Element) -> Option<Vec<Op>> {
    let b = element.local_bounds();
    let (w, h) = (b.w, b.h);
    let closed = |corners: Vec<Point>| {
        let mut ops: Vec<Op> = corners.into_iter().map(Op::Line).collect();
        if let Some(Op::Line(first)) = ops.first().copied() {
            ops[0] = Op::Move(first);
        }
        ops.push(Op::Close);
        ops
    };
    Some(match &element.kind {
        Kind::Rectangle => closed(vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]),
        Kind::Diamond => closed(vec![
            [w / 2.0, 0.0],
            [w, h / 2.0],
            [w / 2.0, h],
            [0.0, h / 2.0],
        ]),
        Kind::Ellipse => closed(
            (0..10)
                .map(|i| {
                    let (sin, cos) = (f64::from(i) / 10.0 * TAU).sin_cos();
                    [w / 2.0 * (1.0 + cos), h / 2.0 * (1.0 + sin)]
                })
                .collect(),
        ),
        Kind::Line(_) | Kind::Arrow(_) | Kind::Freedraw(_) => {
            let points = element.kind.points()?;
            let step = points.len().div_ceil(8).max(1);
            let mut ops: Vec<Op> = points
                .iter()
                .step_by(step)
                .chain(points.last())
                .map(|p| Op::Line(*p))
                .collect();
            if let Some(Op::Line(first)) = ops.first().copied() {
                ops[0] = Op::Move(first);
            }
            ops
        }
        _ => return None,
    })
}

/// What an element looks like at `zoom`. `parts` is filled the first time the hand drawn paths
/// are needed and reused afterwards.
pub fn build(element: &Element, parts: &mut Option<Vec<Part>>, zoom: f64) -> Mesh {
    let mut mesh = Mesh::default();
    if matches!(element.kind, Kind::Text(_)) && element.angle == 0.0 {
        return mesh;
    }
    let b = element.local_bounds();
    let size = b.w.max(b.h) * zoom;
    let origin = sketch::origin(element);
    let mut t = Tessellator {
        zoom,
        stroke: StrokeTessellator::new(),
        fill: FillTessellator::new(),
        buffers: VertexBuffers::new(),
    };
    let simple = if size < SMALL_PX && zoom <= SMALL_ZOOM {
        outline(element)
    } else {
        None
    };
    if size < DOT_PX {
        let side = (DOT_PX / 2.0 / zoom) as f32;
        let (x, y) = ((b.x - origin[0]) as f32, (b.y - origin[1]) as f32);
        mesh.layer(Ink::Stroke).extend([
            [x, y],
            [x + side, y],
            [x + side, y + side],
            [x, y],
            [x + side, y + side],
            [x, y + side],
        ]);
    } else if let Some(ops) = simple {
        let closed = matches!(ops.last(), Some(Op::Close));
        let shape = path(std::slice::from_ref(&ops));
        if closed && element.style.is_filled() {
            t.fill(&shape, false, mesh.layer(Ink::Background));
        }
        let width = element.style.stroke_width;
        t.stroke(&shape, width, None, false, mesh.layer(Ink::Stroke));
    } else {
        for part in parts.get_or_insert_with(|| sketch::parts(element)) {
            let shape = path(&part.ops);
            let into = mesh.layer(part.ink);
            match part.brush {
                Brush::Fill { even_odd } => t.fill(&shape, even_odd, into),
                Brush::Stroke { width, dash } => t.stroke(&shape, width, dash, true, into),
            }
        }
    }
    if element.angle != 0.0 && element.angle.is_finite() {
        let c = element.center();
        let (cx, cy) = ((c[0] - origin[0]) as f32, (c[1] - origin[1]) as f32);
        let (sin, cos) = (element.angle as f32).sin_cos();
        for (_, vertices) in &mut mesh.layers {
            for p in vertices {
                let (x, y) = (p[0] - cx, p[1] - cy);
                *p = [cx + x * cos - y * sin, cy + x * sin + y * cos];
            }
        }
    }
    mesh.layers.retain(|(_, v)| !v.is_empty());
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_canvas::Rect;

    fn square(side: f64) -> Element {
        let rect = Rect {
            x: 50.0,
            y: 50.0,
            w: side,
            h: side,
        };
        let mut e = Element::new("s".into(), Kind::Rectangle, rect);
        e.style.background_color = "#fff".into();
        e
    }

    fn extent(mesh: &Mesh) -> [f32; 4] {
        mesh.layers.iter().flat_map(|(_, v)| v).fold(
            [f32::MAX, f32::MAX, f32::MIN, f32::MIN],
            |a, p| {
                [
                    a[0].min(p[0]),
                    a[1].min(p[1]),
                    a[2].max(p[0]),
                    a[3].max(p[1]),
                ]
            },
        )
    }

    fn area(triangles: &[[f32; 2]]) -> f32 {
        triangles
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| {
                ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1])
                    - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1]))
                    .abs()
                    / 2.0
            })
            .sum()
    }

    #[test]
    fn small_elements_need_no_sketch() {
        let mut parts = None;
        let small = build(&square(100.0), &mut parts, 0.125);
        assert!(parts.is_none());
        let big = build(&square(100.0), &mut parts, 1.0);
        assert!(parts.is_some());
        let count = |m: &Mesh| m.layers.iter().map(|(_, v)| v.len()).sum::<usize>();
        assert!(count(&small) < count(&big));
        assert_eq!(count(&build(&square(4.0), &mut None, 0.125)), 6);
    }

    #[test]
    fn rotation_turns_around_the_centre() {
        let mut e = square(200.0);
        e.rect.h = 100.0;
        e.style.roughness = 0.0;
        let flat = extent(&build(&e, &mut None, 1.0));
        e.angle = std::f64::consts::FRAC_PI_2;
        let turned = extent(&build(&e, &mut None, 1.0));
        assert!((flat[2] - flat[0] - 202.0).abs() < 1.0);
        assert!((turned[3] - turned[1] - 202.0).abs() < 1.0);
        assert!((turned[2] + turned[0] - (flat[2] + flat[0])).abs() < 1.0);
    }

    #[test]
    fn dashes_cover_less_than_a_solid_line() {
        let line = vec![vec![Op::Move([0.0, 0.0]), Op::Line([160.0, 0.0])]];
        let path = path(&line);
        let mut t = Tessellator {
            zoom: 1.0,
            stroke: StrokeTessellator::new(),
            fill: FillTessellator::new(),
            buffers: VertexBuffers::new(),
        };
        let (mut solid, mut dash) = (Vec::new(), Vec::new());
        t.stroke(&path, 2.0, None, false, &mut solid);
        t.stroke(&path, 2.0, Some([8.0, 8.0]), false, &mut dash);
        assert!((area(&solid) - 320.0).abs() < 1.0);
        assert!((area(&dash) - 160.0).abs() < 1.0);
    }

    #[test]
    fn a_self_overlapping_outline_fills_without_holes() {
        // Two squares wound the same way, overlapping: non-zero paints the union once.
        let square = |x: f64| {
            vec![
                Op::Move([x, 0.0]),
                Op::Line([x + 10.0, 0.0]),
                Op::Line([x + 10.0, 10.0]),
                Op::Line([x, 10.0]),
                Op::Close,
            ]
        };
        let mut both = square(0.0);
        both.extend(square(5.0));
        let mut t = Tessellator {
            zoom: 1.0,
            stroke: StrokeTessellator::new(),
            fill: FillTessellator::new(),
            buffers: VertexBuffers::new(),
        };
        let mut filled = Vec::new();
        t.fill(&path(&[both]), false, &mut filled);
        assert!((area(&filled) - 150.0).abs() < 0.1);
    }
}
