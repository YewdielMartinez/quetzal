//! What is painted over the board: what a click would take, the selection and its handles, the
//! shape an arrow would attach to and the marquee. Sizes are in screen pixels.

use eco_canvas::{Element, Kind, Point, Rect, Scene};
use gpui::{point, px, size, Bounds, Hsla, PathBuilder};

use super::interact::Interaction;
use super::paint::{Frame, Item, View};
use super::select::{self, Handle};
use super::tool::Tool;

/// With more selected than this only the box around them all is outlined.
const EACH: usize = 200;
const HANDLE_PX: f32 = 8.0;
/// Space between a shape and the highlight of what an arrow attaches to.
const ATTACH_PX: f64 = 5.0;

fn stroke(view: &View, frame: &mut Frame, points: &[Point], width: f32, color: Hsla) {
    let mut builder = PathBuilder::stroke(px(width));
    for (i, &p) in points.iter().enumerate() {
        let [x, y] = view.at(p);
        if i == 0 {
            builder.move_to(point(px(x), px(y)));
        } else {
            builder.line_to(point(px(x), px(y)));
        }
    }
    // A path too degenerate to build is not painted.
    if let Ok(path) = builder.build() {
        frame.items.push(Item::Path(path, color));
    }
}

/// The closed outline of an element grown by `grow` world units: its shape, or its box.
fn outline(element: &Element, grow: f64) -> Vec<Point> {
    let r = element.local_bounds();
    let c = select::center(r);
    let (hw, hh) = (r.w / 2.0 + grow, r.h / 2.0 + grow);
    let mut points: Vec<Point> = match element.kind {
        Kind::Ellipse => (0..48)
            .map(|i| {
                let a = std::f64::consts::TAU * f64::from(i) / 48.0;
                [c[0] + hw * a.cos(), c[1] + hh * a.sin()]
            })
            .collect(),
        Kind::Diamond => vec![
            [c[0], c[1] - hh],
            [c[0] + hw, c[1]],
            [c[0], c[1] + hh],
            [c[0] - hw, c[1]],
        ],
        _ => vec![
            [c[0] - hw, c[1] - hh],
            [c[0] + hw, c[1] - hh],
            [c[0] + hw, c[1] + hh],
            [c[0] - hw, c[1] + hh],
        ],
    };
    if let Some(&first) = points.first() {
        points.push(first);
    }
    points
        .into_iter()
        .map(|p| select::rotate(p, c, element.angle))
        .collect()
}

/// The box of an element, without its shape.
fn boxed(view: &View, frame: &mut Frame, f: select::Frame, pad: f64, color: Hsla) {
    let corners = f.corners(pad);
    let closed = [corners[0], corners[1], corners[2], corners[3], corners[0]];
    stroke(view, frame, &closed, 1.0, color);
}

fn points_of(element: &Element) -> Vec<Point> {
    let count = element.kind.points().map_or(0, <[_]>::len);
    (0..count).filter_map(|i| element.global_point(i)).collect()
}

fn square(
    view: &View,
    frame: &mut Frame,
    at: Point,
    side: f32,
    radius: f32,
    fill: Hsla,
    border: Hsla,
) {
    let [x, y] = view.at(at);
    frame.items.push(Item::Box {
        bounds: Bounds::new(
            point(px(x - side / 2.0), px(y - side / 2.0)),
            size(px(side), px(side)),
        ),
        fill,
        border,
        radius: px(radius),
    });
}

fn dot(view: &View, frame: &mut Frame, at: Point, side: f32, fill: Hsla, border: Hsla) {
    square(view, frame, at, side, side / 2.0, fill, border);
}

pub fn add(view: &View, scene: &Scene, ui: &Interaction, frame: &mut Frame) {
    guides(view, ui, frame);
    // Under a drag not yet applied only the selection shows, moved along.
    let dragged = view.dragged();
    let view = &dragged;
    let accent: Hsla = view.theme.colors.accent.into();
    let zoom = view.camera.zoom;
    let pad = select::PAD_PX / zoom;
    if let Some(shape) = ui.attach.as_ref().and_then(|id| scene.get(id)) {
        let ring = outline(shape, ATTACH_PX / zoom);
        stroke(view, frame, &ring, 3.0, accent.alpha(0.75));
    }
    let hover = ui
        .hover
        .as_ref()
        .filter(|id| ui.press.is_none() && !ui.selection().contains(id))
        .and_then(|id| scene.get(id));
    if let Some(e) = hover {
        if matches!(e.kind, Kind::Line(_) | Kind::Arrow(_)) {
            stroke(view, frame, &points_of(e), 5.0, accent.alpha(0.35));
        } else {
            stroke(view, frame, &outline(e, pad / 2.0), 2.0, accent.alpha(0.6));
        }
    }
    if let Some(area) = ui.marquee() {
        marquee(view, area, accent, frame);
    }
    let chosen = ui.selection();
    if chosen.is_empty() || ui.draft.is_some() || ui.tool() != Tool::Select {
        return;
    }
    let linear = select::linear(scene, chosen);
    if let Some(e) = linear {
        stroke(view, frame, &points_of(e), 1.0, accent);
    } else {
        if chosen.len() > 1 && chosen.len() <= EACH {
            for element in chosen.iter().filter_map(|id| scene.get(id)) {
                let f = select::Frame {
                    rect: element.local_bounds(),
                    angle: element.angle,
                };
                boxed(view, frame, f, pad / 2.0, accent.alpha(0.6));
            }
        }
        if let Some(f) = select::frame(scene, chosen) {
            boxed(view, frame, f, pad, accent);
        }
    }
    let handles = select::handles(scene, chosen, zoom);
    let fill = view.palette.canvas;
    for &(handle, at) in &handles {
        match handle {
            Handle::Size(..) => square(view, frame, at, HANDLE_PX, 2.0, fill, accent),
            Handle::Rotate => {
                if let Some(f) = select::frame(scene, chosen) {
                    let top = f.world([select::center(f.rect)[0], f.rect.y - pad]);
                    stroke(view, frame, &[top, at], 1.0, accent);
                }
                dot(view, frame, at, HANDLE_PX + 1.0, fill, accent);
            }
            Handle::Point(_) => {
                dot(view, frame, at, HANDLE_PX + 1.0, fill, accent);
            }
            Handle::Middle(_) => {
                dot(view, frame, at, HANDLE_PX - 1.0, accent.alpha(0.45), accent);
            }
        }
    }
}

/// Thin accent lines; equal gaps get a tick at each end.
fn guides(view: &View, ui: &Interaction, frame: &mut Frame) {
    let accent: Hsla = view.theme.colors.accent.into();
    let tick = 4.0 / view.camera.zoom;
    for guide in &ui.snap.guides {
        stroke(view, frame, &[guide.from, guide.to], 1.0, accent);
        if guide.gap {
            let flat = (guide.from[1] - guide.to[1]).abs() < 1e-6;
            let across = if flat { [0.0, tick] } else { [tick, 0.0] };
            for end in [guide.from, guide.to] {
                let a = [end[0] - across[0], end[1] - across[1]];
                let b = [end[0] + across[0], end[1] + across[1]];
                stroke(view, frame, &[a, b], 1.0, accent);
            }
        }
    }
}

fn marquee(view: &View, area: Rect, accent: Hsla, frame: &mut Frame) {
    let [x, y] = view.at([area.x, area.y]);
    let zoom = view.camera.zoom;
    frame.items.push(Item::Box {
        bounds: Bounds::new(
            point(px(x), px(y)),
            size(px((area.w * zoom) as f32), px((area.h * zoom) as f32)),
        ),
        fill: accent.alpha(0.08),
        border: accent,
        radius: px(0.0),
    });
}
