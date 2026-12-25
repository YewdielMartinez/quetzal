//! The quick capture field, over whatever is on screen.

use gpui::{div, prelude::*, px, AnyElement, Context, IntoElement, MouseButton};
use mk_ui::Checkbox;

use crate::app::{self, QuetzalApp};

const WIDTH: f32 = 480.0;

impl QuetzalApp {
    pub(super) fn render_capture(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.capture.as_ref()?;
        let theme = self.theme;
        let c = theme.colors;
        let app = cx.weak_entity();
        let check = div()
            .debug_selector(|| "capture-task".into())
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(
                Checkbox::new("capture-task", &theme)
                    .checked(open.task)
                    .on_change(move |on, window, cx| {
                        // A failed update means the window is gone.
                        let _ = app.update(cx, |app, cx| app.set_capture_task(on, window, cx));
                    }),
            )
            .child("Tarea");
        let hint = if open.busy {
            "Guardando…"
        } else {
            "Enter guarda · Esc cierra"
        };
        let panel = div()
            .debug_selector(|| "capture".into())
            .occlude()
            .w(px(WIDTH))
            .max_w_full()
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(14.0))
            .rounded(px(14.0))
            .border_1()
            .border_color(c.surface_4)
            .bg(c.surface_1)
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(open.field.clone())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(check)
                    .child(
                        div()
                            .text_size(px(theme.typography.ui_size_sm))
                            .text_color(c.muted)
                            .child(hint),
                    ),
            )
            .children(open.error.clone().map(|e| {
                div()
                    .debug_selector(|| "capture-error".into())
                    .text_color(c.warning)
                    .child(e)
            }));
        // While the field is up, the window's own shortcuts would act behind it.
        macro_rules! hold {
            ($element:expr, $($action:ty),+) => {
                $element$(.on_action(|_: &$action, _, _| {}))+
            };
        }
        let panel = hold!(
            panel,
            app::NewNote,
            app::NewTask,
            app::QuickSwitch,
            app::SearchAll,
            app::OpenSettings,
            app::DailyNote,
            app::ToggleBoard,
            app::ToggleGraph,
            app::TogglePreview,
            app::CloseTab,
            app::NextTab,
            app::PrevTab
        );
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .flex()
                .justify_center()
                .items_start()
                .pt(px(96.0))
                .px(px(16.0))
                .bg(gpui::black().opacity(0.25))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, window, cx| {
                        // A click outside never drops what was typed.
                        let field = app.capture.as_ref().map(|c| c.field.clone());
                        if field.is_some_and(|f| f.read(cx).is_blank()) {
                            app.close_capture(window, cx);
                        }
                    }),
                )
                .child(panel)
                .into_any_element(),
        )
    }
}
