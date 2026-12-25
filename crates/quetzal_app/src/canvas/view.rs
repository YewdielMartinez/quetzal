//! The canvas element, its pointer and keyboard input, and the zoom controls.

use std::time::Instant;

use gpui::{
    canvas, div, fill, prelude::*, px, AnyElement, Bounds, ClickEvent, ContentMask, Context,
    DispatchPhase, ExternalPaths, HitboxBehavior, IntoElement, KeyDownEvent, KeyUpEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render, ScrollWheelEvent,
    Window,
};
use mk_ui::Tooltip;

use super::actions::Action;
use super::colors::Palette;
use super::input::point_of;
use super::insert::DraggedFile;
use super::paint::{self, Frame};
use super::{overlay, CanvasView};
use crate::app::GroupSelection;
use crate::icons::{self, AppIcon};

/// The key context of the board, for the shortcuts it takes from the app.
pub const CONTEXT: &str = "QuetzalCanvas";

/// Pixels of one line of the wheel.
const WHEEL_LINE: f32 = 20.0;
/// Zoom of one notch of the wheel (three lines).
const NOTCH_ZOOM: f64 = 1.2;

impl CanvasView {
    pub(crate) fn palette(&self) -> Palette {
        let file = self
            .editor()
            .and_then(|e| e.scene().app_state())
            .and_then(|s| s.get("viewBackgroundColor"))
            .and_then(|c| c.as_str());
        Palette::new(&self.theme, file)
    }

    fn frame(
        &mut self,
        origin: [f32; 2],
        size: [f32; 2],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Frame {
        self.origin = origin;
        self.size = size;
        if std::mem::take(&mut self.fit_pending) {
            let bounds = self.editor().and_then(|e| e.scene().bounds());
            self.camera = super::camera::Camera::fit(bounds, size);
        }
        self.bench_step(window, cx);
        self.show_revealed();
        let palette = self.palette();
        let Some(board) = &self.board else {
            return Frame::default();
        };
        let view = paint::View {
            theme: &self.theme,
            palette,
            camera: self.camera,
            origin,
            size,
            faded: &self.ui.erasing,
            hidden: self.writing.as_ref().map(|w| &w.id),
            grid: self.prefs.grid,
            moving: self.ui.pending.as_ref(),
            cards: &self.cards,
        };
        let scene = board.editor.scene();
        let cache = &mut self.cache;
        let mut frame = paint::prepare(&view, scene, cache, &mut self.pictures, window);
        overlay::add(&view, scene, &self.ui, &mut frame);
        self.load_pictures(window, cx);
        if let Some(demo) = self.demo.take() {
            // The window may still be taking its size.
            let settle = std::time::Duration::from_secs(2);
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(settle).await;
                // A failed update means the window is gone.
                let _ = this.update_in(cx, |view, window, cx| view.run_demo(&demo, window, cx));
            })
            .detach();
        }
        frame
    }

    /// Starts reading the pictures the frame lacked, off the UI thread.
    fn load_pictures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for image in self.pictures.take_dropped() {
            // Not in the atlas: nothing to forget.
            let _ = window.drop_image(image);
        }
        let Some(board) = &self.board else {
            return;
        };
        for job in self.pictures.jobs(board.editor.scene()) {
            let work = cx.background_spawn(async move { job.run() });
            cx.spawn(async move |this, cx| {
                let done = work.await;
                // A failed update means the window is gone.
                let _ = this.update(cx, |view, cx| {
                    view.pictures.done(done);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub(super) fn scroll(&mut self, event: &ScrollWheelEvent, cx: &mut Context<Self>) {
        let delta = point_of(event.delta.pixel_delta(px(WHEEL_LINE)));
        let [mut dx, mut dy] = delta;
        if event.modifiers.control {
            let notches = f64::from(if dy == 0.0 { dx } else { dy }) / f64::from(WHEEL_LINE * 3.0);
            let at = point_of(event.position);
            let anchor = [at[0] - self.origin[0], at[1] - self.origin[1]];
            self.camera.zoom_at(anchor, NOTCH_ZOOM.powf(notches));
        } else {
            // Windows already turns Shift + wheel sideways; other sources may not.
            if event.modifiers.shift && dx == 0.0 {
                (dx, dy) = (dy, 0.0);
            }
            self.camera.pan(dx, dy);
        }
        cx.notify();
    }

    fn surface(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let entity = cx.entity();
        let painter = entity.clone();
        let background = self.palette().canvas;
        canvas(
            move |bounds, window, cx| {
                let start = Instant::now();
                let origin = point_of(bounds.origin);
                let size = [f32::from(bounds.size.width), f32::from(bounds.size.height)];
                let frame = entity.update(cx, |view, cx| view.frame(origin, size, window, cx));
                let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
                (frame, hitbox, start.elapsed())
            },
            move |bounds: Bounds<Pixels>, (frame, hitbox, prepared), window, cx| {
                let start = Instant::now();
                let (pending, count) = (frame.pending, frame.elements);
                if let Some(cursor) = painter.read(cx).cursor() {
                    window.set_cursor_style(cursor, &hitbox);
                }
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    window.paint_quad(fill(bounds, background));
                    paint::draw(frame, window, cx);
                });
                if pending {
                    window.request_animation_frame();
                }
                let spent = prepared + start.elapsed();
                painter.update(cx, |view, cx| view.painted(spent, count, window, cx));
                // Window listeners, so a drag goes on outside the canvas.
                let view = painter.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        let inside = hitbox.is_hovered(window);
                        view.update(cx, |view, cx| view.moved(event, inside, window, cx));
                    }
                });
                // Told before anything can stop it: what a drag on the panel changes is one
                // step, from the button going down to it coming up.
                let view = painter.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                    if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                        view.update(cx, |view, _| view.holding = true);
                    }
                });
                let view = painter.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        view.update(cx, |view, cx| view.release(event, window, cx));
                    } else if view.read(cx).holding {
                        view.update(cx, |view, cx| view.let_go(cx));
                    }
                });
            },
        )
        .size_full()
        .into_any_element()
    }

    fn controls(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let c = theme.colors;
        let button = |id: &'static str| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .flex_none()
                .h(px(28.0))
                .min_w(px(28.0))
                .rounded(px(14.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| s.bg(c.surface_3))
        };
        let percent = format!("{:.0} %", self.camera.zoom * 100.0);
        div()
            .absolute()
            .right(px(12.0))
            .bottom(px(10.0))
            .occlude()
            .flex()
            .items_center()
            .gap(px(2.0))
            .p(px(3.0))
            .rounded(px(17.0))
            .bg(c.surface_2)
            .child(
                button("canvas-fit")
                    .tooltip(Tooltip::text(&theme, "Ver todo"))
                    .child(icons::icon(AppIcon::FitAll, 15.0, c.muted))
                    .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.fit(cx))),
            )
            .child(
                button("canvas-zoom")
                    .w(px(58.0))
                    .text_size(px(theme.typography.ui_size_xs))
                    .text_color(c.muted)
                    .tooltip(Tooltip::text(&theme, "Volver al 100 %"))
                    .child(percent)
                    .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.zoom_to(1.0, cx))),
            )
            .into_any_element()
    }
}

impl Render for CanvasView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let c = theme.colors;
        if !self.focus.is_focused(window) {
            // The release of the key went somewhere else.
            self.space = false;
        }
        let empty = self.writing.is_none()
            && self.ui.draft.is_none()
            && self.ui.press.is_none()
            && self
                .editor()
                .is_some_and(|e| e.scene().elements().is_empty());
        let message: Option<(&str, String)> = if let Some(error) = &self.error {
            Some((
                "No se pudo leer esta pizarra",
                format!("{error}. El archivo no se modifica."),
            ))
        } else if self.board.is_none() {
            Some(("Abriendo la pizarra…", String::new()))
        } else {
            empty.then(|| {
                (
                    "Pizarra vacía",
                    "Elige una figura arriba, o haz doble clic para escribir.".into(),
                )
            })
        };
        let ready = self.board.is_some();
        div()
            .track_focus(&self.focus)
            .relative()
            .flex_1()
            .min_h_0()
            .size_full()
            .overflow_hidden()
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                view.key_down(event, window, cx);
            }))
            .on_key_up(cx.listener(|view, event: &KeyUpEvent, _, cx| {
                view.key_up(event, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event, window, cx| view.press(event, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|view, event, window, cx| view.context_press(event, window, cx)),
            )
            .key_context(CONTEXT)
            .on_action(cx.listener(|view, _: &GroupSelection, window, cx| {
                if view.focus.is_focused(window) && !view.modal {
                    view.run_action(Action::Group, window, cx);
                } else {
                    // Typing in a field of the board: the app's own use of the key.
                    cx.propagate();
                }
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|view, event, window, cx| view.press(event, window, cx)),
            )
            .on_scroll_wheel(cx.listener(|view, event, _, cx| view.scroll(event, cx)))
            .on_drop(cx.listener(|view, paths: &ExternalPaths, window, cx| {
                let at = point_of(window.mouse_position());
                let at = view.to_world(at);
                view.drop_files(paths.paths().to_vec(), at, window, cx);
            }))
            .on_drop(cx.listener(|view, file: &DraggedFile, window, cx| {
                let at = view.to_world(point_of(window.mouse_position()));
                view.drop_dragged(file.0.clone(), at, cx);
            }))
            .child(self.surface(cx))
            .children(message.map(|(title, detail)| {
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(6.0))
                    .px(px(24.0))
                    .text_color(c.muted)
                    .child(title)
                    .child(
                        div()
                            .max_w(px(480.0))
                            .text_center()
                            .text_size(px(theme.typography.ui_size_sm))
                            .child(detail),
                    )
            }))
            .children(self.writing_overlay(window, cx))
            .children(ready.then(|| self.chrome(cx)))
            .children(ready.then(|| self.context_menu(cx)))
            .children(ready.then(|| self.controls(cx)))
    }
}

impl gpui::Focusable for CanvasView {
    fn focus_handle(&self, _: &gpui::App) -> gpui::FocusHandle {
        self.focus.clone()
    }
}
