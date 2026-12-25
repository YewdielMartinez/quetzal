//! A board inside a note: read and measured off the UI thread, then painted like the board but
//! read only. The frame is as wide as the text (or as asked) and as tall as the drawing needs.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use eco_canvas::{Rect, Scene};
use gpui::{
    fill, px, size, App, AppContext as _, AvailableSpace, Bounds, ContentMask, Element, ElementId,
    EntityId, GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels, Style, Window,
};
use mk_theme::Theme;
use quetzal_vault::Card;

use super::cache::Cache;
use super::camera::Camera;
use super::colors::Palette;
use super::paint::{self, Frame, View};
use super::pictures::Pictures;

const PAD: f64 = 16.0;
/// Decoded pictures each embedded board keeps: they show small, and a note may hold many.
const PICTURE_BUDGET: usize = 32 * 1024 * 1024;
const MIN_H: f64 = 80.0;
const MAX_H: f64 = 720.0;

/// What the file was when it was read.
pub type Stamp = (SystemTime, u64);

/// A board as an embed shows it.
pub struct Drawing {
    scene: Scene,
    cards: HashMap<String, Card>,
    cache: Cache,
    pub pictures: Pictures,
}

impl Drawing {
    /// Slow: off the UI thread.
    pub fn read(path: &Path, cards: impl FnOnce(&[String]) -> Vec<Card>) -> Option<Drawing> {
        let (scene, _) = eco_canvas::store::load(path).ok()?;
        let links: Vec<String> = scene
            .elements()
            .iter()
            .filter(|e| super::link::is_card(e))
            .filter_map(|e| super::link::of(e).map(str::to_string))
            .collect();
        let cards = cards(&links);
        let mut cache = Cache::default();
        let all: Vec<_> = scene.elements().iter().collect();
        let zoom = fit(scene.bounds(), 700.0).1;
        cache.prebuild(&all, zoom.bucket());
        Some(Drawing {
            cards: links.into_iter().zip(cards).collect(),
            cache,
            pictures: Pictures::with_budget(PICTURE_BUDGET),
            scene,
        })
    }

    pub fn bounds(&self) -> Option<Rect> {
        self.scene.bounds()
    }

    pub fn is_empty(&self) -> bool {
        self.scene.elements().is_empty()
    }
}

/// The height of a frame `width` wide and the view of the drawing in it: centred, never larger
/// than life.
pub fn fit(bounds: Option<Rect>, width: f64) -> (f64, Camera) {
    let b = bounds.unwrap_or_default();
    let (bw, bh) = (b.w.max(1.0), b.h.max(1.0));
    let zoom = ((width - PAD * 2.0).max(1.0) / bw)
        .min((MAX_H - PAD * 2.0) / bh)
        .min(1.0);
    let height = (bh * zoom + PAD * 2.0).max(MIN_H);
    let camera = Camera {
        x: b.x + b.w / 2.0 - width / 2.0 / zoom,
        y: b.y + b.h / 2.0 - height / 2.0 / zoom,
        zoom,
    };
    (height, camera)
}

/// Nanoseconds spent on embedded boards since they were last asked, for `--scroll-bench`.
static PAINTING: AtomicU64 = AtomicU64::new(0);

pub fn take_painting() -> Duration {
    Duration::from_nanos(PAINTING.swap(0, Ordering::Relaxed))
}

fn spent(since: Instant) {
    PAINTING.fetch_add(since.elapsed().as_nanos() as u64, Ordering::Relaxed);
}

/// The element that paints a [`Drawing`].
pub struct BoardPicture {
    pub drawing: Rc<RefCell<Drawing>>,
    pub theme: Theme,
    /// `|400`.
    pub width: Option<u32>,
    /// Told when a picture of the board is ready.
    pub owner: EntityId,
}

impl IntoElement for BoardPicture {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl BoardPicture {
    fn prepare(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) -> Frame {
        let drawing = self.drawing.clone();
        let mut drawing = drawing.borrow_mut();
        let drawing = &mut *drawing;
        let size = [f32::from(bounds.size.width), f32::from(bounds.size.height)];
        let (_, camera) = fit(drawing.scene.bounds(), f64::from(size[0]));
        let nothing = HashSet::new();
        let view = View {
            theme: &self.theme,
            palette: self.palette(&drawing.scene),
            camera,
            origin: [f32::from(bounds.origin.x), f32::from(bounds.origin.y)],
            size,
            faded: &nothing,
            hidden: None,
            grid: false,
            moving: None,
            cards: &drawing.cards,
        };
        let frame = paint::prepare(
            &view,
            &drawing.scene,
            &mut drawing.cache,
            &mut drawing.pictures,
            window,
        );
        for image in drawing.pictures.take_dropped() {
            // Not in the atlas: nothing to forget.
            let _ = window.drop_image(image);
        }
        for job in drawing.pictures.jobs(&drawing.scene) {
            let (shared, owner) = (self.drawing.clone(), self.owner);
            let work = cx.background_spawn(async move { job.run() });
            cx.spawn(async move |cx| {
                let done = work.await;
                shared.borrow_mut().pictures.done(done);
                // A failed update means the app is closing.
                let _ = cx.update(|cx| cx.notify(owner));
            })
            .detach();
        }
        frame
    }

    fn palette(&self, scene: &Scene) -> Palette {
        let file = scene
            .app_state()
            .and_then(|s| s.get("viewBackgroundColor"))
            .and_then(|c| c.as_str());
        Palette::new(&self.theme, file)
    }
}

impl Element for BoardPicture {
    type RequestLayoutState = ();
    type PrepaintState = Option<Frame>;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, ()) {
        let bounds = self.drawing.borrow().bounds();
        let asked = self.width.map(|w| px(w as f32));
        let layout =
            window.request_measured_layout(Style::default(), move |known, available, _, _| {
                let room = known.width.unwrap_or(match available.width {
                    AvailableSpace::Definite(width) => width,
                    _ => px(600.0),
                });
                let width = asked.map_or(room, |asked| asked.min(room));
                let (height, _) = fit(bounds, f64::from(f32::from(width)));
                size(width, px(height as f32))
            });
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Frame> {
        // Scrolled out of sight: nothing is computed.
        let seen = window.content_mask().bounds;
        let start = Instant::now();
        let frame = bounds
            .intersects(&seen)
            .then(|| self.prepare(bounds, window, cx));
        spent(start);
        frame
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        frame: &mut Option<Frame>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let Some(frame) = frame.take() else {
            return;
        };
        let start = Instant::now();
        let background = self.palette(&self.drawing.borrow().scene).canvas;
        let pending = frame.pending;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            window.paint_quad(fill(bounds, background).corner_radii(px(8.0)));
            paint::draw(frame, window, cx);
        });
        if pending {
            window.request_animation_frame();
        }
        spent(start);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_follows_the_width_and_never_magnifies() {
        let bounds = Some(Rect {
            x: 100.0,
            y: 0.0,
            w: 800.0,
            h: 400.0,
        });
        let (height, camera) = fit(bounds, 432.0);
        assert_eq!((camera.zoom, height), (0.5, 232.0));
        assert_eq!(camera.to_screen([500.0, 200.0]), [216.0, 116.0]);
        let (height, camera) = fit(bounds, 2000.0);
        assert_eq!((camera.zoom, height), (1.0, 432.0));
        let tall = Some(Rect {
            x: 0.0,
            y: 0.0,
            w: 10.0,
            h: 5000.0,
        });
        assert_eq!(fit(tall, 600.0).0, MAX_H);
        assert_eq!(fit(None, 600.0).0, MIN_H);
    }
}
