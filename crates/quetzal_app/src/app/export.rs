//! "Exportar" and "Copiar como imagen": what is chosen in the dialog, and the work, off the UI
//! thread.

use std::path::PathBuf;
use std::sync::Arc;

use eco_canvas::{ElementId, Scene};
use eco_export::ExportSize;
use gpui::{
    AppContext as _, ClipboardItem, Context, Hsla, Image, ImageFormat, RenderImage, Task, Window,
};
use mk_ui::toast::Toast;

use super::{Dialog, QuetzalApp};
use crate::canvas::export::{self, Choice, Format};
use crate::canvas::store;

/// Larger boards are exported without a preview.
const PREVIEW_PIXELS: u64 = 6_000_000;
const PREVIEW: (u32, u32) = (760, 340);

/// The export dialog, over the board as it was when it was opened.
pub struct Export {
    board: String,
    scene: Arc<Scene>,
    pub selection: Vec<ElementId>,
    pub only_selection: bool,
    pub svg: bool,
    /// 1, 2 or 3.
    pub scale: u8,
    pub background: bool,
    pub embed: bool,
    pub dark: bool,
    /// Of the PNG at 1x, 2x and 3x, once computed.
    pub sizes: Option<Result<[ExportSize; 3], String>>,
    pub preview: Option<Arc<RenderImage>>,
    _task: Option<Task<()>>,
}

/// A change in the dialog.
#[derive(Debug, Clone, Copy)]
pub enum Set {
    Selection(bool),
    Svg(bool),
    Scale(u8),
    Background(bool),
    Embed(bool),
    Dark(bool),
}

impl Export {
    pub fn choice(&self) -> Choice {
        Choice {
            format: if self.svg {
                Format::Svg
            } else {
                Format::Png(self.scale)
            },
            ids: self.only_selection.then(|| self.selection.clone()),
            background: self.background,
            embed: self.embed,
            dark: self.dark,
        }
    }

    pub fn preview_background(&self) -> Hsla {
        export::preview_background(&self.scene, self.dark)
    }

    pub fn file_name(&self) -> String {
        export::default_name(&self.board, &self.choice())
    }

    /// What keeps it from being exported.
    pub fn problem(&self) -> Option<String> {
        match self.sizes.as_ref()? {
            Err(e) => Some(e.clone()),
            Ok(sizes) => {
                let size = sizes.get(usize::from(self.scale).saturating_sub(1))?;
                (!self.svg && !size.fits).then(|| {
                    "La imagen es demasiado grande; baja la escala o exporta una selección".into()
                })
            }
        }
    }
}

fn thumbnail(png: &[u8]) -> Option<Arc<RenderImage>> {
    let picture = image::load_from_memory(png).ok()?;
    let mut small = picture.thumbnail(PREVIEW.0, PREVIEW.1).into_rgba8();
    for pixel in small.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(small)])))
}

type Measured = (Result<[ExportSize; 3], String>, Option<Arc<RenderImage>>);

fn measure(scene: &Scene, mut choice: Choice) -> Measured {
    let sizes = export::sizes(scene, &choice);
    let small = sizes
        .as_ref()
        .is_ok_and(|s| s[0].fits && s[0].width * s[0].height <= PREVIEW_PIXELS);
    let preview = small.then(|| {
        (choice.format, choice.embed) = (Format::Png(1), false);
        thumbnail(&export::render(scene, &choice).ok()?)
    });
    (sizes, preview.flatten())
}

fn downloads(fallback: &std::path::Path) -> PathBuf {
    dirs::download_dir()
        .or_else(dirs::document_dir)
        .unwrap_or_else(|| fallback.to_path_buf())
}

impl QuetzalApp {
    fn open_board_scene(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(String, Scene, Vec<ElementId>)> {
        self.canvas.view.update(cx, |view, cx| {
            view.settle(cx);
            let board = store::name_of(view.path()?);
            let scene = view.editor()?.scene().clone();
            Some((board, scene, view.selection().to_vec()))
        })
    }

    pub fn ask_export(&mut self, cx: &mut Context<Self>) {
        let Some((board, scene, selection)) = self.open_board_scene(cx) else {
            return;
        };
        if scene.elements().is_empty() {
            return self.toast(Toast::info("La pizarra está vacía"), cx);
        }
        self.dialog = Some(Dialog::Export(Box::new(Export {
            board,
            scene: Arc::new(scene),
            selection,
            only_selection: false,
            svg: false,
            scale: 2,
            background: true,
            embed: true,
            dark: self.settings.export_dark,
            sizes: None,
            preview: None,
            _task: None,
        })));
        self.measure_export(cx);
    }

    pub fn set_export(&mut self, set: Set, cx: &mut Context<Self>) {
        let Some(Dialog::Export(state)) = &mut self.dialog else {
            return;
        };
        let redo = matches!(set, Set::Selection(_) | Set::Background(_) | Set::Dark(_));
        match set {
            Set::Selection(on) => state.only_selection = on && !state.selection.is_empty(),
            Set::Svg(on) => state.svg = on,
            Set::Scale(scale) => state.scale = scale.clamp(1, 3),
            Set::Background(on) => state.background = on,
            Set::Embed(on) => state.embed = on,
            Set::Dark(on) => state.dark = on,
        }
        if let Set::Dark(on) = set {
            self.settings.export_dark = on;
            self.persist_soon(cx);
        }
        if redo {
            self.measure_export(cx);
        }
        cx.notify();
    }

    /// The sizes and the preview, off the UI thread.
    fn measure_export(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Export(state)) = &mut self.dialog else {
            return;
        };
        let (scene, choice) = (state.scene.clone(), state.choice());
        let work = cx.background_spawn(async move { measure(&scene, choice) });
        state.sizes = None;
        state._task = Some(cx.spawn(async move |this, cx| {
            let (sizes, preview) = work.await;
            // A failed update means the window is gone.
            let _ = this.update(cx, |app, cx| {
                let Some(Dialog::Export(state)) = &mut app.dialog else {
                    return;
                };
                state.sizes = Some(sizes);
                if let Some(old) = std::mem::replace(&mut state.preview, preview) {
                    cx.defer(move |cx| cx.drop_image(old, None));
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// "Exportar": asks where, then writes.
    pub(super) fn export_board(&mut self, state: Export, cx: &mut Context<Self>) {
        if state.problem().is_some() {
            // The dialog says why and stays.
            self.dialog = Some(Dialog::Export(Box::new(state)));
            return;
        }
        let (choice, name) = (state.choice(), state.file_name());
        let scene = state.scene.clone();
        if let Some(image) = state.preview {
            cx.defer(move |cx| cx.drop_image(image, None));
        }
        let picked = cx.prompt_for_new_path(&downloads(&self.vault_dir), Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else {
                return;
            };
            let path = export::with_extension(path, choice.format);
            let target = path.clone();
            let done = cx
                .background_spawn(async move {
                    export::write_atomic(&target, &export::render(&scene, &choice)?)
                })
                .await;
            // A failed update means the window is gone.
            let _ = this.update(cx, |app, cx| match done {
                Ok(()) => {
                    let shown = path.clone();
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let toast = Toast::success(format!("Exportada como {name}"))
                        .action("Mostrar en carpeta", move |_, cx| cx.reveal_path(&shown));
                    app.toast(toast, cx);
                }
                Err(e) => app.notify_user(format!("No se pudo exportar: {e}"), cx),
            });
        })
        .detach();
    }

    /// The selection, or the whole board, to the clipboard as a PNG.
    pub fn copy_board_image(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some((_, scene, selection)) = self.open_board_scene(cx) else {
            return;
        };
        let ids = (!selection.is_empty()).then_some(selection);
        let dark = self.settings.export_dark;
        let work = cx.background_spawn(async move { export::for_clipboard(&scene, ids, dark) });
        cx.spawn(async move |this, cx| {
            let png = work.await;
            // A failed update means the window is gone.
            let _ = this.update(cx, |app, cx| match png {
                Ok(bytes) => {
                    let image = Image::from_bytes(ImageFormat::Png, bytes);
                    cx.write_to_clipboard(ClipboardItem::new_image(&image));
                    app.toast(Toast::success(export::copied_notice(dark)), cx);
                }
                Err(e) => app.notify_user(format!("No se pudo copiar: {e}"), cx),
            });
        })
        .detach();
    }
}
