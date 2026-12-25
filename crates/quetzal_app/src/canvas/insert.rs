//! Pictures coming onto the board: chosen, dropped or pasted. They are read and checked off the
//! UI thread, placed side by side and added as one undo step.

use std::collections::HashSet;
use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use eco_canvas::{
    Command, Editor, Element, ImageType, Kind, Point, Scene, MAX_IMAGE_BYTES, MAX_IMAGE_PIXELS,
    MAX_IMAGE_SIDE,
};
use gpui::{AppContext as _, Context, PathPromptOptions, Window};
use serde_json::Value;

use super::os_clipboard;
use super::{clock, CanvasEvent, CanvasView};
use crate::tree::FileRef;

/// Between two pictures placed together, in scene units.
const GAP: f64 = 20.0;
/// In a row before the next one starts.
const PER_ROW: usize = 5;
/// At once.
const MAX_AT_ONCE: usize = 100;
/// The pictures of a board, as text in its file: under its 50 MB limit, with room for the rest.
const MAX_BOARD_PICTURES: usize = 46 * 1024 * 1024;

/// A file of the tree being dragged, on its way to the board.
pub struct DraggedFile(pub FileRef);

pub enum Source {
    Path(PathBuf),
    /// From the clipboard.
    Bytes(Vec<u8>),
    /// A `CF_DIB` of the clipboard.
    Bitmap(Vec<u8>),
}

/// What is to be added, and why the rest was not.
#[derive(Default)]
pub struct Prepared {
    pub elements: Vec<Element>,
    pub files: Vec<(String, Value)>,
    pub refused: Vec<String>,
}

fn read(source: Source) -> Result<Vec<u8>, &'static str> {
    const TOO_LARGE: &str = "supera 10 MB";
    let bytes = match source {
        Source::Bytes(bytes) => bytes,
        Source::Bitmap(dib) => {
            os_clipboard::bitmap_to_png(&dib).ok_or("el mapa de bits no se pudo leer")?
        }
        Source::Path(path) => {
            let mut bytes = Vec::new();
            // Only a plain file: a pipe or a device could be read for ever.
            let file = File::open(path)
                .ok()
                .filter(|f| f.metadata().is_ok_and(|m| m.is_file()))
                .ok_or("no se pudo leer")?;
            file.take(MAX_IMAGE_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| "no se pudo leer")?;
            bytes
        }
    };
    if bytes.len() > MAX_IMAGE_BYTES {
        return Err(TOO_LARGE);
    }
    Ok(bytes)
}

fn check(bytes: &[u8]) -> Result<(), &'static str> {
    if ImageType::sniff(bytes).is_none() {
        return Err("no es una imagen PNG, JPEG, GIF o WebP");
    }
    let info = eco_canvas::image_info(bytes).map_err(|_| "la imagen está dañada")?;
    let pixels = u64::from(info.width) * u64::from(info.height);
    if info.width > MAX_IMAGE_SIDE || info.height > MAX_IMAGE_SIDE || pixels > MAX_IMAGE_PIXELS {
        return Err("tiene demasiados píxeles");
    }
    Ok(())
}

/// Moves the boxes into rows side by side, the whole centred on `at`.
fn arrange(elements: &mut [Element], at: Point) {
    let rows: Vec<(f64, f64)> = elements
        .chunks(PER_ROW)
        .map(|row| {
            let width = row.iter().map(|e| e.rect.w + GAP).sum::<f64>() - GAP;
            let height = row.iter().map(|e| e.rect.h).fold(0.0, f64::max);
            (width, height)
        })
        .collect();
    let height = rows.iter().map(|(_, h)| h + GAP).sum::<f64>() - GAP;
    let widest = rows.iter().map(|(w, _)| *w).fold(0.0, f64::max);
    let mut y = at[1] - height / 2.0;
    for (row, (_, tall)) in elements.chunks_mut(PER_ROW).zip(rows) {
        let mut x = at[0] - widest / 2.0;
        for element in row {
            element.rect.x = x;
            element.rect.y = y;
            x += element.rect.w + GAP;
        }
        y += tall + GAP;
    }
}

/// Reads and checks every source, and makes their elements no larger than `fit`. `held` is what
/// the pictures of the board already weigh. Slow: off the UI thread.
pub fn prepare(
    sources: Vec<(String, Source)>,
    at: Point,
    fit: [f64; 2],
    now: u64,
    seed: u64,
    mut held: usize,
) -> Prepared {
    let mut scratch = Editor::new(Scene::new(), seed);
    scratch.set_now(now);
    let mut out = Prepared::default();
    let mut known = HashSet::new();
    let extra = sources.len().saturating_sub(MAX_AT_ONCE);
    for (name, source) in sources.into_iter().take(MAX_AT_ONCE) {
        let mut refuse = |why: &str| out.refused.push(format!("«{name}»: {why}"));
        let bytes = match read(source).and_then(|b| check(&b).map(|()| b)) {
            Ok(bytes) => bytes,
            Err(why) => {
                refuse(why);
                continue;
            }
        };
        let id = eco_canvas::image_file_id(&bytes);
        let weight = if known.contains(&id) {
            0
        } else {
            bytes.len() / 3 * 4 + 64
        };
        if held + weight > MAX_BOARD_PICTURES {
            refuse("la pizarra superaría su límite de 50 MB");
            continue;
        }
        let Ok(placed) = scratch.insert_image(&bytes, at, fit) else {
            refuse("no se pudo insertar");
            continue;
        };
        held += weight;
        known.insert(id);
        out.files.extend(placed.file);
        if let Command::Add(elements) = placed.command {
            out.elements.extend(elements);
        }
    }
    if extra > 0 {
        out.refused
            .push(format!("{extra} más: máximo {MAX_AT_ONCE} a la vez"));
    }
    arrange(&mut out.elements, at);
    out
}

/// One notice for everything refused.
pub fn refusal(refused: &[String]) -> Option<String> {
    let first = refused.first()?;
    Some(match refused.len() {
        1 => format!("No se insertó {first}"),
        n => format!("No se insertaron {n} imágenes. La primera, {first}"),
    })
}

/// What the pictures on the board weigh in its file.
fn weight(scene: &Scene) -> usize {
    let mut seen = HashSet::new();
    scene
        .elements()
        .iter()
        .filter_map(|e| match &e.kind {
            Kind::Image(image) => image.file.as_deref(),
            _ => None,
        })
        .filter(|id| seen.insert(*id))
        .filter_map(|id| scene.file(id)?.get("dataURL")?.as_str())
        .map(str::len)
        .sum()
}

fn label(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl CanvasView {
    /// Pictures are still being read, to be added or to be shown.
    #[cfg(test)]
    pub fn busy_with_pictures(&self) -> bool {
        self.inserting > 0 || !self.pictures.all_ready()
    }

    /// The window forgets the pictures no longer kept, once it is not being updated.
    pub(super) fn release_pictures(&mut self, cx: &mut Context<Self>) {
        let dropped = self.pictures.take_dropped();
        if !dropped.is_empty() {
            cx.defer(move |cx| {
                for image in dropped {
                    cx.drop_image(image, None);
                }
            });
        }
    }

    /// Adds pictures centred on `at`, in the background.
    pub(super) fn insert(
        &mut self,
        sources: Vec<(String, Source)>,
        at: Point,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(held) = self.editor().map(|e| weight(e.scene())) else {
            return;
        };
        if sources.is_empty() {
            return;
        }
        // No larger than most of what shows.
        let area = self.camera.visible(self.size);
        let fit = [(area.w * 0.6).max(64.0), (area.h * 0.6).max(64.0)];
        let (now, seed) = clock();
        let path = self.path.clone();
        let work = cx.background_spawn(async move { prepare(sources, at, fit, now, seed, held) });
        self.inserting += 1;
        cx.spawn_in(window, async move |this, cx| {
            let prepared = work.await;
            // A failed update means the window is gone.
            let _ = this.update_in(cx, |view, window, cx| {
                view.inserting = view.inserting.saturating_sub(1);
                if view.path != path || view.board.is_none() {
                    return;
                }
                view.settle(cx);
                view.add_pictures(prepared, window, cx);
            });
        })
        .detach();
    }

    fn add_pictures(&mut self, prepared: Prepared, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(message) = refusal(&prepared.refused) {
            cx.emit(CanvasEvent::Notice(message));
        }
        if prepared.elements.is_empty() {
            return;
        }
        let ids = prepared.elements.iter().map(|e| e.id.clone()).collect();
        self.act(window, cx, |ui, editor, _| {
            for (id, file) in prepared.files {
                if editor.scene().file(&id).is_none() {
                    editor.add_file(&id, file);
                }
            }
            if editor.apply(Command::Add(prepared.elements)).is_ok() {
                ui.pick(editor.scene(), ids);
            }
        });
        window.focus(&self.focus);
    }

    /// Files dropped on the board, or chosen.
    pub fn add_files(
        &mut self,
        paths: Vec<PathBuf>,
        at: Point,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sources = paths
            .into_iter()
            .map(|p| (label(&p), Source::Path(p)))
            .collect();
        self.insert(sources, at, window, cx);
    }

    /// Files dropped on the board: pictures are added; boards are imported from the list.
    pub fn drop_files(
        &mut self,
        paths: Vec<PathBuf>,
        at: Point,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.modal || self.board.is_none() {
            return;
        }
        let (boards, others): (Vec<_>, Vec<_>) =
            paths.into_iter().partition(|p| super::store::is_board(p));
        if !boards.is_empty() {
            cx.emit(CanvasEvent::Notice(
                "Para importar una pizarra, suéltala en la lista de pizarras".into(),
            ));
        }
        self.add_files(others, at, window, cx);
    }

    /// A file of the tree was dropped on the board; the app knows what it is.
    pub(super) fn drop_dragged(&mut self, file: FileRef, at: Point, cx: &mut Context<Self>) {
        if !self.modal && self.board.is_some() {
            cx.emit(CanvasEvent::Dropped(file, at));
        }
    }

    /// "Insertar imagen": asks for the files.
    pub fn pick_images(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settle(cx);
        if self.board.is_none() {
            return;
        }
        let at = self.middle();
        let path = self.path.clone();
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Insertar imagen".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let _ = this.update_in(cx, |view, window, cx| {
                if view.path == path {
                    view.add_files(paths, at, window, cx);
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_canvas::Rect;

    fn boxed(id: usize, w: f64, h: f64) -> Element {
        let rect = Rect {
            x: 0.0,
            y: 0.0,
            w,
            h,
        };
        Element::new(format!("e{id}").into(), Kind::Rectangle, rect)
    }

    #[test]
    fn several_are_placed_side_by_side_without_overlap() {
        let mut boxes: Vec<Element> = (0..7).map(|i| boxed(i, 100.0, 50.0)).collect();
        arrange(&mut boxes, [0.0, 0.0]);
        for (i, a) in boxes.iter().enumerate() {
            for b in &boxes[i + 1..] {
                let apart = a.rect.x + a.rect.w <= b.rect.x
                    || b.rect.x + b.rect.w <= a.rect.x
                    || a.rect.y + a.rect.h <= b.rect.y
                    || b.rect.y + b.rect.h <= a.rect.y;
                assert!(apart);
            }
        }
        assert_eq!(boxes[0].rect.y, boxes[4].rect.y);
        assert!(boxes[5].rect.y > boxes[0].rect.y);
        assert_eq!((boxes[0].rect.x, boxes[0].rect.y), (-290.0, -60.0));
    }

    #[test]
    fn what_is_too_large_or_not_a_picture_is_refused_with_its_name() {
        let big = vec![0; MAX_IMAGE_BYTES + 1];
        let prepared = prepare(
            vec![
                ("grande.png".into(), Source::Bytes(big)),
                ("nota.txt".into(), Source::Bytes(b"hola".to_vec())),
                ("falta.png".into(), Source::Path("C:/no/existe.png".into())),
            ],
            [0.0; 2],
            [100.0; 2],
            1,
            1,
            0,
        );
        assert!(prepared.elements.is_empty());
        assert_eq!(prepared.refused.len(), 3);
        assert!(prepared.refused[0].contains("10 MB"));
        assert!(refusal(&prepared.refused).is_some_and(|m| m.contains("3 imágenes")));
    }
}
