//! The pictures of a board on screen: decoded off the UI thread at a size suited to the zoom,
//! kept within a memory budget, and forgotten with the board.
//!
//! A frame asks with [`Pictures::show`]; what is missing is noted, and [`Pictures::jobs`] hands a
//! few at a time to whoever runs them off the thread. When one ends, [`Pictures::done`] keeps it
//! and the next frame asks for the rest.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use eco_canvas::{Element, ElementId, Kind, Scene, MAX_IMAGE_BYTES};
use eco_export::DecodedImage;
use gpui::RenderImage;

use super::pixels::{self, Look};

/// Pixels kept, as bytes. What the last frame shows is never dropped.
pub const BUDGET: usize = 256 * 1024 * 1024;
/// Decodes running at once: each holds a whole photo for a moment.
const PARALLEL: usize = 4;
const MIN_SIDE: u32 = 64;
const MAX_SIDE: u32 = 4096;

/// A picture as one element shows it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Key {
    file: String,
    /// The most pixels of a side it was decoded with, a power of two.
    side: u32,
    /// [`Look`] as bits: crop, mirrors, angle, box and opacity.
    look: [u32; 10],
}

struct Slot {
    /// `None`: it could not be decoded.
    image: Option<Arc<RenderImage>>,
    bytes: usize,
    used: u64,
}

struct Base {
    pixels: Arc<DecodedImage>,
    used: u64,
}

enum Source {
    /// The `dataURL` of the file.
    Url(String),
    /// Already decoded: only the look is made.
    Pixels(Arc<DecodedImage>),
}

/// One picture to make. [`Job::run`] is slow: off the UI thread.
pub struct Job {
    key: Key,
    look: Look,
    source: Source,
    board: u64,
}

pub struct Done {
    key: Key,
    board: u64,
    made: Option<(Arc<RenderImage>, usize)>,
    base: Option<Arc<DecodedImage>>,
}

pub enum Shown {
    Ready(Arc<RenderImage>),
    Loading,
    /// Damaged, too large or not in the file.
    Broken,
}

pub struct Pictures {
    slots: HashMap<Key, Slot>,
    /// Decoded pictures of turned elements, so turning them does not decode again.
    bases: HashMap<(String, u32), Base>,
    /// What each element showed last, on screen while the right one is made.
    last: HashMap<ElementId, Key>,
    wanted: Vec<(Key, Look)>,
    asked: HashSet<Key>,
    running: HashSet<Key>,
    dropped: Vec<Arc<RenderImage>>,
    frame: u64,
    /// Which board the jobs running belong to.
    board: u64,
    pub budget: usize,
}

impl Default for Pictures {
    fn default() -> Self {
        Self {
            slots: HashMap::new(),
            bases: HashMap::new(),
            last: HashMap::new(),
            wanted: Vec::new(),
            asked: HashSet::new(),
            running: HashSet::new(),
            dropped: Vec::new(),
            frame: 0,
            board: 0,
            budget: BUDGET,
        }
    }
}

/// The crop, mirrors, turn and opacity of an image element.
pub fn look_of(element: &Element) -> Look {
    let flip = match &element.kind {
        Kind::Image(image) => image.scale.map(|v| v < 0.0),
        _ => [false; 2],
    };
    let crop = element.crop().map_or([0.0, 0.0, 1.0, 1.0], |c| {
        [
            c.x / c.natural_width,
            c.y / c.natural_height,
            c.width / c.natural_width,
            c.height / c.natural_height,
        ]
    });
    // Whole quarter degrees: a turn by hand does not make a picture per pixel moved.
    let step = std::f64::consts::PI / 720.0;
    let angle = if element.angle.is_finite() {
        (element.angle / step).round() * step
    } else {
        0.0
    };
    let b = element.local_bounds();
    Look {
        crop,
        flip,
        angle,
        // An upright picture is stretched by the GPU.
        size: if angle == 0.0 {
            [1.0, 1.0]
        } else {
            [b.w.round(), b.h.round()]
        },
        opacity: (element.style.opacity / 100.0).clamp(0.0, 1.0) as f32,
    }
}

fn bits(look: &Look) -> [u32; 10] {
    let [a, b, c, d] = look.crop.map(|v| (v as f32).to_bits());
    [
        a,
        b,
        c,
        d,
        u32::from(look.flip[0]),
        u32::from(look.flip[1]),
        (look.angle as f32).to_bits(),
        (look.size[0] as f32).to_bits(),
        (look.size[1] as f32).to_bits(),
        look.opacity.to_bits(),
    ]
}

/// The pixels a side of the whole picture is decoded with, for an element `screen` pixels long.
pub fn side_for(screen: f64, shown_part: f64) -> u32 {
    let wanted = (screen / shown_part.clamp(0.01, 1.0)).ceil();
    let wanted = wanted.clamp(f64::from(MIN_SIDE), f64::from(MAX_SIDE)) as u32;
    wanted.next_power_of_two()
}

fn decode(url: &str, side: u32) -> Option<DecodedImage> {
    let (head, body) = url.strip_prefix("data:")?.split_once(',')?;
    if !head.ends_with(";base64") || body.len() > MAX_IMAGE_BYTES / 3 * 4 + 4 {
        return None;
    }
    let bytes = STANDARD.decode(body).ok()?;
    eco_export::decode_image(&bytes, side).ok()
}

fn render_image(width: u32, height: u32, bgra: Vec<u8>) -> Option<(Arc<RenderImage>, usize)> {
    let bytes = bgra.len();
    let buffer = image::RgbaImage::from_raw(width, height, bgra)?;
    if width == 0 || height == 0 {
        return None;
    }
    let image = RenderImage::new(vec![image::Frame::new(buffer)]);
    Some((Arc::new(image), bytes))
}

impl Job {
    pub fn run(self) -> Done {
        let pixels = match self.source {
            Source::Pixels(pixels) => Some(pixels),
            Source::Url(url) => decode(&url, self.key.side).map(Arc::new),
        };
        let made = pixels.as_ref().and_then(|pixels| {
            let (w, h, bgra) = pixels::shown(pixels, &self.look);
            render_image(w, h, bgra)
        });
        Done {
            key: self.key,
            board: self.board,
            made,
            base: pixels.filter(|_| self.look.angle != 0.0),
        }
    }
}

impl Pictures {
    pub fn with_budget(budget: usize) -> Self {
        Self {
            budget,
            ..Self::default()
        }
    }

    /// A new frame begins.
    pub fn frame(&mut self) {
        self.frame += 1;
        self.wanted.clear();
        self.asked.clear();
    }

    /// What to paint for an image element `screen` pixels long on its longer side.
    pub fn show(&mut self, element: &Element, screen: f64) -> Shown {
        let Kind::Image(image) = &element.kind else {
            return Shown::Broken;
        };
        let Some(file) = &image.file else {
            return Shown::Broken;
        };
        let look = look_of(element);
        let part = look.crop[2].min(look.crop[3]);
        let key = Key {
            file: file.clone(),
            side: side_for(screen, part),
            look: bits(&look),
        };
        let frame = self.frame;
        if let Some(slot) = self.slots.get_mut(&key) {
            slot.used = frame;
            return match &slot.image {
                Some(image) => {
                    let image = image.clone();
                    self.last.insert(element.id.clone(), key);
                    Shown::Ready(image)
                }
                None => Shown::Broken,
            };
        }
        if !self.running.contains(&key) && self.asked.insert(key.clone()) {
            self.wanted.push((key, look));
        }
        let old = self.last.get(&element.id).and_then(|k| {
            let slot = self.slots.get_mut(k)?;
            slot.used = frame;
            slot.image.clone()
        });
        old.map_or(Shown::Loading, Shown::Ready)
    }

    /// The jobs to start now, a few at a time. `scene` holds the files.
    pub fn jobs(&mut self, scene: &Scene) -> Vec<Job> {
        let mut jobs = Vec::new();
        let free = PARALLEL.saturating_sub(self.running.len());
        for (key, look) in std::mem::take(&mut self.wanted) {
            if jobs.len() >= free {
                break;
            }
            let base = self.bases.get_mut(&(key.file.clone(), key.side));
            let source = if let Some(base) = base {
                base.used = self.frame;
                Source::Pixels(base.pixels.clone())
            } else {
                let url = scene
                    .file(&key.file)
                    .and_then(|f| f.get("dataURL")?.as_str());
                match url {
                    Some(url) => Source::Url(url.to_string()),
                    None => {
                        self.slots.insert(
                            key,
                            Slot {
                                image: None,
                                bytes: 0,
                                used: self.frame,
                            },
                        );
                        continue;
                    }
                }
            };
            self.running.insert(key.clone());
            jobs.push(Job {
                key,
                look,
                source,
                board: self.board,
            });
        }
        jobs
    }

    /// Keeps what a job made, unless its board is gone.
    pub fn done(&mut self, done: Done) {
        if done.board != self.board {
            return;
        }
        self.running.remove(&done.key);
        if let Some(pixels) = done.base {
            self.bases.insert(
                (done.key.file.clone(), done.key.side),
                Base {
                    pixels,
                    used: self.frame,
                },
            );
        }
        let (image, bytes) = done
            .made
            .map_or((None, 0), |(image, bytes)| (Some(image), bytes));
        self.slots.insert(
            done.key,
            Slot {
                image,
                bytes,
                used: self.frame,
            },
        );
        self.trim();
    }

    /// Bytes of pixels held.
    pub fn held(&self) -> usize {
        let images: usize = self.slots.values().map(|s| s.bytes).sum();
        let bases: usize = self.bases.values().map(|b| b.pixels.rgba.len()).sum();
        images + bases
    }

    /// Nothing is being decoded or waiting for it.
    pub fn all_ready(&self) -> bool {
        self.running.is_empty() && self.wanted.is_empty()
    }

    /// Drops the least recently shown until the budget holds; the last frame's stay.
    fn trim(&mut self) {
        let mut held = self.held();
        if held <= self.budget {
            return;
        }
        self.bases.retain(|_, base| {
            let keep = base.used >= self.frame || held <= self.budget;
            if !keep {
                held -= base.pixels.rgba.len();
            }
            keep
        });
        let mut old: Vec<(u64, Key)> = self
            .slots
            .iter()
            .filter(|(_, s)| s.used < self.frame && s.image.is_some())
            .map(|(k, s)| (s.used, k.clone()))
            .collect();
        old.sort_by_key(|(used, _)| *used);
        for (_, key) in old {
            if held <= self.budget {
                break;
            }
            if let Some(slot) = self.slots.remove(&key) {
                held -= slot.bytes;
                self.dropped.extend(slot.image);
            }
        }
    }

    /// The images no longer kept, for the window to forget too.
    pub fn take_dropped(&mut self) -> Vec<Arc<RenderImage>> {
        std::mem::take(&mut self.dropped)
    }

    /// The board is gone: everything goes.
    pub fn clear(&mut self) {
        self.board += 1;
        let images = self.slots.drain().filter_map(|(_, s)| s.image);
        self.dropped.extend(images);
        self.bases.clear();
        self.last.clear();
        self.running.clear();
        self.wanted.clear();
        self.asked.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_canvas::{Command, Editor, Rect};

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        let pixels = image::RgbaImage::from_pixel(w, h, image::Rgba([9, 8, 7, 255]));
        image::DynamicImage::ImageRgba8(pixels)
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    fn board(files: &[Vec<u8>]) -> Editor {
        let mut editor = Editor::new(Scene::new(), 1);
        for bytes in files {
            let placed = editor
                .insert_image(bytes, [0.0, 0.0], [500.0, 500.0])
                .unwrap();
            if let Some((id, file)) = placed.file {
                editor.add_file(&id, file);
            }
            editor.apply(placed.command).unwrap();
        }
        editor
    }

    fn run(pictures: &mut Pictures, editor: &Editor, screen: f64) -> usize {
        pictures.frame();
        for element in editor.scene().elements() {
            pictures.show(element, screen);
        }
        let jobs = pictures.jobs(editor.scene());
        let count = jobs.len();
        for job in jobs {
            pictures.done(job.run());
        }
        count
    }

    #[test]
    fn decodes_once_at_the_size_of_the_zoom_and_shows_the_old_one_meanwhile() {
        let editor = board(&[png(1024, 512)]);
        let mut pictures = Pictures::default();
        let element = editor.scene().elements()[0].clone();
        pictures.frame();
        assert!(matches!(pictures.show(&element, 100.0), Shown::Loading));
        assert_eq!(run(&mut pictures, &editor, 100.0), 1);
        assert_eq!(run(&mut pictures, &editor, 100.0), 0);
        assert_eq!(pictures.held(), 128 * 64 * 4);
        pictures.frame();
        // Closer: the small one stays on screen until the large one is ready.
        assert!(matches!(pictures.show(&element, 600.0), Shown::Ready(_)));
        assert_eq!(run(&mut pictures, &editor, 600.0), 1);
        assert_eq!(pictures.held(), (128 * 64 + 1024 * 512) * 4);
        assert_eq!(side_for(1e9, 1.0), MAX_SIDE);
        assert_eq!(side_for(100.0, 0.5), 256);
    }

    #[test]
    fn the_budget_drops_what_is_not_shown_and_closing_drops_everything() {
        let editor = board(&[png(256, 256), png(256, 255)]);
        let mut pictures = Pictures {
            budget: 300_000,
            ..Pictures::default()
        };
        let all = editor.scene().elements().to_vec();
        for (i, element) in all.iter().enumerate() {
            pictures.frame();
            pictures.show(element, 256.0);
            for job in pictures.jobs(editor.scene()) {
                pictures.done(job.run());
            }
            assert!(pictures.held() <= 300_000, "{i}");
        }
        assert_eq!(pictures.take_dropped().len(), 1);
        pictures.clear();
        assert_eq!((pictures.held(), pictures.take_dropped().len()), (0, 1));
    }

    #[test]
    fn a_damaged_picture_is_broken_once_and_late_jobs_are_ignored() {
        let mut bytes = png(64, 64);
        bytes.truncate(40);
        let mut editor = board(&[bytes]);
        let mut pictures = Pictures::default();
        assert_eq!(run(&mut pictures, &editor, 64.0), 1);
        let element = editor.scene().elements()[0].clone();
        assert!(matches!(pictures.show(&element, 64.0), Shown::Broken));
        assert_eq!(run(&mut pictures, &editor, 64.0), 0);
        // Not in the file at all.
        let lost = Kind::Image(eco_canvas::Image {
            file: Some("nada".into()),
            scale: [1.0, 1.0],
        });
        let rect = Rect {
            x: 0.0,
            y: 0.0,
            w: 10.0,
            h: 10.0,
        };
        editor
            .apply(Command::Add(vec![Element::new("x".into(), lost, rect)]))
            .unwrap();
        run(&mut pictures, &editor, 64.0);
        let lost = editor.scene().elements()[1].clone();
        assert!(matches!(pictures.show(&lost, 64.0), Shown::Broken));
        // A job of a board that was closed.
        let editor = board(&[png(64, 64)]);
        pictures.frame();
        pictures.show(&editor.scene().elements()[0], 64.0);
        let jobs = pictures.jobs(editor.scene());
        pictures.clear();
        for job in jobs {
            pictures.done(job.run());
        }
        assert_eq!(pictures.held(), 0);
    }
}
