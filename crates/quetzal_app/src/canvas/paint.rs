//! One frame of the board: [`prepare`] culls and places, [`draw`] paints.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eco_canvas::{Element, ElementId, Kind, Rect, Scene, Text, TextAlign, VerticalAlign};
use gpui::{
    fill, point, px, quad, size, App, BorderStyle, Bounds, Hsla, Path, Pixels, RenderImage,
    ShapedLine, Window,
};
use mk_theme::Theme;
use quetzal_vault::Card;

use super::cache::Cache;
use super::camera::Camera;
use super::colors::{Ink, Palette};
use super::interact::Pending;
use super::mesh::Mesh;
use super::pictures::{Pictures, Shown};
use super::snap::GRID;
use super::{card_paint, link, sketch, text};

/// Time a frame may spend rebuilding meshes for a new zoom level before showing the old ones.
const REBUILD_BUDGET: Duration = Duration::from_millis(4);
/// World units around an element its drawing may reach: arrowheads and unsteady strokes.
const MARGIN: f64 = 40.0;
/// Text smaller than this on screen is a bar, and smaller than [`SKIP_PX`] nothing.
const BAR_PX: f32 = 6.0;
const SKIP_PX: f32 = 2.0;
/// With more elements than this in view, the tiny ones share one path per colour: thousands of
/// paths do not fit in a frame.
const CROWD: usize = 1500;
/// Tiny: under this size on screen, where which of two overlapping ones is on top cannot be told.
const TINY_PX: f64 = 40.0;
/// The grid is left out when its lines would be closer than this.
const GRID_MIN_PX: f64 = 8.0;

// Nearly every item is one of the two large ones: boxing would only add an allocation each.
#[allow(clippy::large_enum_variant)]
pub enum Item {
    Path(Path<Pixels>, Hsla),
    Quad(Bounds<Pixels>, Hsla),
    Image(Bounds<Pixels>, Arc<RenderImage>),
    /// A filled box with a border of one pixel: handles and the marquee.
    Box {
        bounds: Bounds<Pixels>,
        fill: Hsla,
        border: Hsla,
        radius: Pixels,
    },
    Icon {
        path: gpui::SharedString,
        bounds: Bounds<Pixels>,
        color: Hsla,
    },
    Line {
        line: ShapedLine,
        origin: gpui::Point<Pixels>,
        height: Pixels,
    },
}

#[derive(Default)]
pub struct Frame {
    pub items: Vec<Item>,
    /// Some meshes are of another zoom level: draw again.
    pub pending: bool,
    pub elements: usize,
}

/// How far what the eraser marked fades.
const FADED: f32 = 0.25;

pub struct View<'a> {
    pub theme: &'a Theme,
    pub palette: Palette,
    pub camera: Camera,
    /// Of the canvas element, in window pixels.
    pub origin: [f32; 2],
    pub size: [f32; 2],
    /// What the eraser is about to delete.
    pub faded: &'a HashSet<ElementId>,
    /// The text whose editor is on top of it.
    pub hidden: Option<&'a ElementId>,
    pub grid: bool,
    /// A drag painted before it is applied.
    pub moving: Option<&'a Pending>,
    /// What each card link leads to.
    pub cards: &'a HashMap<String, Card>,
}

pub fn visible(element: &Element, area: Rect) -> bool {
    let b = element.aabb();
    let m = MARGIN + element.style.stroke_width * 4.0;
    b.x - m <= area.x + area.w
        && b.x + b.w + m >= area.x
        && b.y - m <= area.y + area.h
        && b.y + b.h + m >= area.y
}

fn append(path: &mut Path<Pixels>, vertices: &[[f32; 2]], at: [f32; 2], scale: f32) {
    let to = |p: [f32; 2]| point(px(at[0] + p[0] * scale), px(at[1] + p[1] * scale));
    let solid = gpui::point(0.0_f32, 1.0);
    for t in vertices.as_chunks::<3>().0 {
        path.push_triangle((to(t[0]), to(t[1]), to(t[2])), (solid, solid, solid));
    }
}

fn place(vertices: &[[f32; 2]], at: [f32; 2], scale: f32) -> Path<Pixels> {
    let first = vertices.first().map_or([0.0; 2], |p| *p);
    let mut path = Path::new(point(
        px(at[0] + first[0] * scale),
        px(at[1] + first[1] * scale),
    ));
    append(&mut path, vertices, at, scale);
    path
}

/// The shared paths of the tiny elements, fills apart so they stay under the strokes.
#[derive(Default)]
struct Shared {
    fills: Vec<(Hsla, Path<Pixels>)>,
    strokes: Vec<(Hsla, Path<Pixels>)>,
}

impl Shared {
    fn add(&mut self, ink: Ink, color: Hsla, vertices: &[[f32; 2]], at: [f32; 2], scale: f32) {
        let paths = if ink == Ink::Stroke {
            &mut self.strokes
        } else {
            &mut self.fills
        };
        match paths.iter_mut().find(|(c, _)| *c == color) {
            Some((_, path)) => append(path, vertices, at, scale),
            None => paths.push((color, place(vertices, at, scale))),
        }
    }

    /// Before anything that must stay on top of them.
    fn flush(&mut self, frame: &mut Frame) {
        let paths = self.fills.drain(..).chain(self.strokes.drain(..));
        frame
            .items
            .extend(paths.map(|(color, path)| Item::Path(path, color)));
    }
}

impl View<'_> {
    /// This view as what is being dragged sees it: moved along.
    pub(super) fn dragged(&self) -> View<'_> {
        let mut camera = self.camera;
        if let Some(pending) = self.moving {
            camera.x -= pending.by[0];
            camera.y -= pending.by[1];
        }
        View {
            theme: self.theme,
            palette: self.palette,
            camera,
            origin: self.origin,
            size: self.size,
            faded: self.faded,
            hidden: self.hidden,
            grid: self.grid,
            moving: None,
            cards: self.cards,
        }
    }

    /// A world point in window pixels.
    pub(super) fn at(&self, p: [f64; 2]) -> [f32; 2] {
        let s = self.camera.to_screen(p);
        [s[0] + self.origin[0], s[1] + self.origin[1]]
    }

    fn color(&self, element: &Element, ink: Ink) -> Option<Hsla> {
        let style = &element.style;
        let color = match ink {
            Ink::Stroke => self.palette.resolve(&style.stroke_color, style.opacity),
            Ink::Background => self.palette.resolve(&style.background_color, style.opacity),
            Ink::Hatch => self.palette.hatch(&style.background_color, style.opacity),
            Ink::Canvas => Some(self.palette.canvas),
            Ink::Muted => Some(self.palette.muted),
        }?;
        let container = match &element.kind {
            Kind::Text(t) => t.container.as_ref(),
            _ => None,
        };
        let marked =
            self.faded.contains(&element.id) || container.is_some_and(|c| self.faded.contains(c));
        Some(if marked {
            color.alpha(color.a * FADED)
        } else {
            color
        })
    }

    fn mesh(&self, element: &Element, mesh: &Mesh, shared: Option<&mut Shared>, frame: &mut Frame) {
        let at = self.at(sketch::origin(element));
        let scale = self.camera.zoom as f32;
        let layers = mesh.layers.iter().filter_map(|(ink, vertices)| {
            let color = self.color(element, *ink)?;
            Some((*ink, color, vertices))
        });
        match shared {
            Some(shared) => {
                for (ink, color, vertices) in layers {
                    shared.add(ink, color, vertices, at, scale);
                }
            }
            None => frame.items.extend(
                layers.map(|(_, color, vertices)| Item::Path(place(vertices, at, scale), color)),
            ),
        }
    }

    /// Paints the picture of an image element; else answers what to say in its place.
    fn picture(
        &self,
        element: &Element,
        pictures: &mut Pictures,
        window: &Window,
        frame: &mut Frame,
    ) -> Option<&'static str> {
        let own = element.local_bounds();
        let longest = own.w.max(own.h) * self.camera.zoom * f64::from(window.scale_factor());
        match pictures.show(element, longest) {
            Shown::Loading => Some("Cargando imagen…"),
            Shown::Broken => Some("Imagen no disponible"),
            Shown::Ready(image) => {
                let b = element.aabb();
                let [x, y] = self.at([b.x, b.y]);
                let zoom = self.camera.zoom as f32;
                let bounds = Bounds::new(
                    point(px(x), px(y)),
                    size(px(b.w as f32 * zoom), px(b.h as f32 * zoom)),
                );
                frame.items.push(Item::Image(bounds, image));
                if self.faded.contains(&element.id) {
                    let veil = self.palette.canvas.alpha(1.0 - FADED);
                    frame.items.push(Item::Quad(bounds, veil));
                }
                None
            }
        }
    }

    /// The words that fill the box of an element.
    fn words(
        &self,
        element: &Element,
        words: &Text,
        color: Hsla,
        behind: bool,
        window: &Window,
        frame: &mut Frame,
    ) {
        let zoom = self.camera.zoom as f32;
        let font_px = words.font_size as f32 * zoom;
        if !font_px.is_finite() || font_px < SKIP_PX {
            return;
        }
        let b = element.local_bounds();
        let [x, y] = self.at([b.x, b.y]);
        let (w, h) = (b.w as f32 * zoom, b.h as f32 * zoom);
        if font_px < BAR_PX {
            frame.items.push(Item::Quad(
                Bounds::new(point(px(x), px(y + h / 2.0 - 0.5)), size(px(w), px(1.0))),
                color.alpha(color.a * 0.5),
            ));
            return;
        }
        let shown = text::quantize(font_px);
        let line_h = shown * words.line_height as f32;
        let lines: Vec<String> = text::lines(&words.text).collect();
        let top = text::block_y(words.vertical, y, h, line_h * lines.len() as f32);
        let bottom = self.origin[1] + self.size[1];
        for (i, line) in lines.into_iter().enumerate() {
            let line_y = top + line_h * i as f32;
            if line.is_empty() || line_y > bottom || line_y + line_h < self.origin[1] {
                continue;
            }
            let font = text::face(self.theme, words.font_family);
            let line = text::shape(window, line, font, shown, color);
            let line_x = text::line_x(words.align, x, w, f32::from(line.width));
            if behind {
                // An arrow does not cross out its own label.
                frame.items.push(Item::Quad(
                    Bounds::new(
                        point(px(line_x - 2.0), px(line_y)),
                        size(line.width + px(4.0), px(line_h)),
                    ),
                    self.palette.canvas,
                ));
            }
            frame.items.push(Item::Line {
                line,
                origin: point(px(line_x), px(line_y)),
                height: px(line_h),
            });
        }
    }

    fn label(&self, element: &Element, label: &str, window: &Window, frame: &mut Frame) {
        let words = Text {
            font_size: 14.0,
            font_family: 2,
            align: TextAlign::Center,
            vertical: VerticalAlign::Middle,
            ..Text::new(label)
        };
        self.words(element, &words, self.palette.muted, false, window, frame);
    }
}

pub fn prepare(
    view: &View,
    scene: &Scene,
    cache: &mut Cache,
    pictures: &mut Pictures,
    window: &Window,
) -> Frame {
    let area = view.camera.visible(view.size);
    let bucket = view.camera.bucket();
    let mut frame = Frame::default();
    pictures.frame();
    let mut spent = Duration::ZERO;
    if view.grid {
        grid(view, area, &mut frame);
    }
    let dragged = view.dragged();
    let moved_area = dragged.camera.visible(dragged.size);
    let moves = |e: &Element| view.moving.is_some_and(|p| p.ids.contains(&e.id));
    let seen: Vec<_> = scene
        .elements()
        .iter()
        .filter(|e| visible(e, if moves(e) { moved_area } else { area }))
        .collect();
    frame.elements = seen.len();
    let crowded = seen.len() > CROWD;
    let mut shared = Shared::default();
    let still = view;
    for element in seen {
        let view = if moves(element) { &dragged } else { still };
        let size = element.aabb();
        let tiny = crowded && size.w.max(size.h) * view.camera.zoom < TINY_PX;
        let readable = matches!(&element.kind, Kind::Text(t)
            if t.font_size * view.camera.zoom >= f64::from(BAR_PX));
        if !tiny && (!matches!(element.kind, Kind::Text(_)) || readable) {
            shared.flush(&mut frame);
        }
        let upright = element.angle == 0.0;
        if let Kind::Text(words) = &element.kind {
            // A card shows its target as it is now, not the words in the file.
            if words
                .container
                .as_ref()
                .and_then(|c| scene.get(c))
                .is_some_and(|c| c.link.is_some() && link::is_card(c))
            {
                continue;
            }
            if view.hidden == Some(&element.id)
                || words.font_size * view.camera.zoom < f64::from(SKIP_PX)
            {
                continue;
            }
        }
        if let (Kind::Text(words), true) = (&element.kind, upright) {
            let behind = words
                .container
                .as_ref()
                .and_then(|c| scene.get(c))
                .is_some_and(|c| matches!(c.kind, Kind::Arrow(_)));
            if let Some(color) = view.color(element, Ink::Stroke) {
                view.words(element, words, color, behind, window, &mut frame);
            }
            continue;
        }
        // What stands in for a picture that is not on screen yet, or cannot be.
        let mut missing = None;
        if matches!(element.kind, Kind::Image(_)) {
            match view.picture(element, pictures, window, &mut frame) {
                Some(label) => missing = Some(label),
                None => {
                    if element.link.is_some() && !tiny {
                        let found = link::of(element).and_then(|l| view.cards.get(l));
                        card_paint::mark(view, element, found, window, &mut frame);
                    }
                    continue;
                }
            }
        }
        let mesh: Arc<Mesh> = match cache.stale(element, bucket) {
            Some(old) if spent >= REBUILD_BUDGET => {
                frame.pending = true;
                old
            }
            Some(_) => {
                let start = Instant::now();
                let new = cache.get(element, bucket);
                spent += start.elapsed();
                new
            }
            None => cache.get(element, bucket),
        };
        view.mesh(element, &mesh, tiny.then_some(&mut shared), &mut frame);
        match element.kind {
            Kind::Unknown => view.label(element, "No compatible", window, &mut frame),
            Kind::Image(_) => {
                if let Some(label) = missing {
                    view.label(element, label, window, &mut frame);
                }
            }
            _ => {}
        }
        if element.link.is_some() && !tiny {
            shared.flush(&mut frame);
            if link::is_card(element) {
                let found = link::of(element).and_then(|l| view.cards.get(l));
                card_paint::face(view, element, scene, found, window, &mut frame);
            } else {
                let found = link::of(element).and_then(|l| view.cards.get(l));
                card_paint::mark(view, element, found, window, &mut frame);
            }
        }
    }
    shared.flush(&mut frame);
    frame
}

/// The grid under everything, while it is wide enough to help.
fn grid(view: &View, area: Rect, frame: &mut Frame) {
    let zoom = view.camera.zoom;
    if GRID * zoom < GRID_MIN_PX {
        return;
    }
    let ink: Hsla = view.theme.colors.text.into();
    let [left, top] = view.origin;
    let [width, height] = view.size;
    let axes = [(area.x, area.w), (area.y, area.h)];
    for (axis, (start, length)) in axes.into_iter().enumerate() {
        let first = (start / GRID).ceil() as i64;
        let last = ((start + length) / GRID).floor() as i64;
        for i in first..=last {
            let v = i as f64 * GRID;
            let [x, y] = view.at(if axis == 0 { [v, 0.0] } else { [0.0, v] });
            // Every fifth line a little stronger.
            let color = ink.alpha(if i % 5 == 0 { 0.11 } else { 0.05 });
            let bounds = if axis == 0 {
                Bounds::new(point(px(x.floor()), px(top)), size(px(1.0), px(height)))
            } else {
                Bounds::new(point(px(left), px(y.floor())), size(px(width), px(1.0)))
            };
            frame.items.push(Item::Quad(bounds, color));
        }
    }
}

pub fn draw(frame: Frame, window: &mut Window, cx: &mut App) {
    for item in frame.items {
        match item {
            Item::Path(path, color) => window.paint_path(path, color),
            Item::Quad(bounds, color) => window.paint_quad(fill(bounds, color)),
            Item::Image(bounds, image) => {
                // One that cannot be drawn is left out.
                let _ = window.paint_image(bounds, Default::default(), image, 0, false);
            }
            Item::Box {
                bounds,
                fill,
                border,
                radius,
            } => window.paint_quad(quad(
                bounds,
                radius,
                fill,
                px(1.0),
                border,
                BorderStyle::Solid,
            )),
            Item::Icon {
                path,
                bounds,
                color,
            } => {
                let identity = gpui::TransformationMatrix::unit();
                // An icon that cannot be drawn is left out.
                let _ = window.paint_svg(bounds, path, identity, color, cx);
            }
            Item::Line {
                line,
                origin,
                height,
            } => {
                // A line that cannot be drawn is left out.
                let _ = line.paint(origin, height, window, cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_reaches_the_view_is_painted() {
        let area = Rect {
            x: 0.0,
            y: 0.0,
            w: 800.0,
            h: 600.0,
        };
        let at = |x: f64| {
            let rect = Rect {
                x,
                y: 0.0,
                w: 100.0,
                h: 100.0,
            };
            Element::new("e".into(), Kind::Rectangle, rect)
        };
        assert!(visible(&at(0.0), area));
        assert!(visible(&at(-120.0), area));
        assert!(!visible(&at(-400.0), area));
        assert!(!visible(&at(1000.0), area));
        // A line drawn leftwards from its origin.
        let line = eco_canvas::Linear::line(vec![[0.0, 0.0], [-600.0, 0.0]]);
        let rect = Rect {
            x: 1000.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        };
        assert!(visible(
            &Element::new("l".into(), Kind::Line(line), rect),
            area
        ));
    }
}
