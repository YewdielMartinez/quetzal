//! Copy, cut and paste in Excalidraw's format. Plain text becomes a text element. A large
//! clipboard is read off the UI thread.

use eco_canvas::store::{MAX_BYTES, MAX_ELEMENTS};
use eco_canvas::{CanvasError, Command, Editor, ElementId, Kind, Paste, Point, Scene};
use gpui::{AppContext as _, ClipboardEntry, ClipboardItem, Context, Window};

use super::actions::Action;
use super::insert::Source;
use super::interact::{Env, Interaction};
use super::{clock, draw, fit, look, text, CanvasEvent, CanvasView};

/// The widest a pasted text grows before it is wrapped.
const TEXT_WIDTH: f64 = 600.0;
const TEXT_CHARS: usize = 20_000;

impl CanvasView {
    pub(super) fn copy(&mut self, cx: &mut Context<Self>) {
        self.settle(cx);
        let copied = self
            .editor()
            .and_then(|e| eco_canvas::copy(e.scene(), self.ui.selection()));
        if let Some(copied) = copied {
            cx.write_to_clipboard(ClipboardItem::new_string(copied));
        }
    }

    pub(super) fn cut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.copy(cx);
        self.run_action(Action::Delete, window, cx);
    }

    /// Where a paste lands: at the pointer, or in the middle of the view.
    fn drop_point(&self) -> Point {
        let menu = self.menu_at.filter(|_| self.menu.is_open());
        let at = menu.or(self.pointer).unwrap_or([
            self.origin[0] + self.size[0] / 2.0,
            self.origin[1] + self.size[1] / 2.0,
        ]);
        self.to_world(at)
    }

    fn refuse(&self, message: &str, cx: &mut Context<Self>) {
        cx.emit(CanvasEvent::Notice(message.into()));
    }

    pub(crate) fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settle(cx);
        if self.board.is_none() {
            return;
        }
        // Files copied in the explorer: gpui would answer their paths as one text.
        let files = (self.system.files)();
        if !files.is_empty() {
            let at = self.drop_point();
            self.add_files(files, at, window, cx);
            return;
        }
        let item = cx.read_from_clipboard();
        let picture = item.as_ref().and_then(|i| match i.entries().first() {
            Some(ClipboardEntry::Image(image)) => Some(image.bytes.clone()),
            _ => None,
        });
        if let Some(bytes) = picture {
            let at = self.drop_point();
            let source = vec![("Imagen pegada".to_string(), Source::Bytes(bytes))];
            self.insert(source, at, window, cx);
            return;
        }
        let Some(text) = item.and_then(|item| item.text()).filter(|t| !t.is_empty()) else {
            if let Some(dib) = (self.system.bitmap)() {
                let at = self.drop_point();
                let source = vec![("Imagen pegada".to_string(), Source::Bitmap(dib))];
                self.insert(source, at, window, cx);
            }
            return;
        };
        if text.len() as u64 > MAX_BYTES {
            self.refuse("Lo que hay en el portapapeles es demasiado grande", cx);
            return;
        }
        let (at, path, seed) = (self.drop_point(), self.path.clone(), clock().1);
        // Read against an empty scene, away from the window: the new ids are random.
        let work = cx.background_spawn(async move {
            let read = Editor::new(Scene::new(), seed).paste(&text, at);
            (read, text)
        });
        cx.spawn_in(window, async move |this, cx| {
            let (read, text) = work.await;
            // A failed update means the window is gone.
            let _ = this.update_in(cx, |view, window, cx| {
                if view.path != path || view.board.is_none() {
                    return;
                }
                view.settle(cx);
                view.pasted(read, &text, at, window, cx);
            });
        })
        .detach();
    }

    fn pasted(
        &mut self,
        read: Result<Paste, CanvasError>,
        text: &str,
        at: Point,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match read {
            Ok(Paste::Elements(pasted)) => {
                let there = self.editor().map_or(0, |e| e.scene().elements().len());
                if there + pasted.ids.len() > MAX_ELEMENTS {
                    self.refuse(
                        "Con lo pegado la pizarra superaría su límite de elementos",
                        cx,
                    );
                    return;
                }
                self.act(window, cx, |ui, editor, _| {
                    for (id, file) in pasted.files {
                        if editor.scene().file(&id).is_none() {
                            editor.add_file(&id, file);
                        }
                    }
                    if editor.apply(pasted.command).is_ok() {
                        ui.pick(editor.scene(), pasted.ids);
                    }
                });
            }
            Ok(Paste::NotOurs) => {
                let text = text.replace('\r', "");
                let text = text.trim_matches('\n');
                if text.trim().is_empty() {
                    return;
                }
                if text.chars().take(TEXT_CHARS + 1).count() > TEXT_CHARS {
                    self.refuse(
                        "El texto es demasiado largo para pegarlo (máximo 20 000 caracteres)",
                        cx,
                    );
                    return;
                }
                self.act(window, cx, |ui, editor, env| {
                    ui.paste_text(editor, env, text, at);
                });
            }
            Err(CanvasError::TooLarge) => {
                self.refuse("Lo pegado es demasiado grande para la pizarra", cx);
            }
            Err(e) => self.refuse(&format!("No se pudo pegar: {e}"), cx),
        }
    }
}

impl Interaction {
    /// Selects what was just added, without the texts inside shapes.
    pub(super) fn pick(&mut self, scene: &Scene, ids: Vec<ElementId>) {
        self.tool = super::tool::Tool::Select;
        self.locked = false;
        self.selection = ids
            .into_iter()
            .filter(|id| {
                scene
                    .get(id)
                    .is_some_and(|e| !matches!(&e.kind, Kind::Text(t) if t.container.is_some()))
            })
            .collect();
    }

    fn paste_text(&mut self, editor: &mut Editor, env: Env, typed: &str, at: Point) {
        let id = editor.rng().element_id();
        let seed = editor.rng().seed();
        let mut element = draw::text(id.clone(), at, None, env.pen, seed);
        look::dress(&mut element, env.look);
        if let Kind::Text(t) = &mut element.kind {
            let widest = text::lines(typed)
                .map(|line| (env.measure)(&line, t.font_family, t.font_size))
                .fold(0.0, f64::max);
            if widest > TEXT_WIDTH {
                t.auto_resize = false;
                element.rect.w = TEXT_WIDTH;
            }
        }
        editor.begin();
        if editor.apply(Command::Add(vec![element])).is_ok() {
            fit::layout(editor, &id, Some(typed), env.measure);
            if let Some(middle) = editor.scene().get(&id).map(|e| e.center()) {
                let _ = editor.apply(Command::Translate {
                    ids: vec![id.clone()],
                    by: [at[0] - middle[0], at[1] - middle[1]],
                });
            }
            self.pick(editor.scene(), vec![id]);
        }
        editor.commit();
    }
}
