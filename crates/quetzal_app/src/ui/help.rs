//! The "how to format" sheet: `assets/help/markdown.md` drawn with the preview's renderer.

use gpui::{
    div, prelude::*, px, AnyElement, ClickEvent, Context, FontWeight, IntoElement, MouseButton,
    Window,
};
use mk_icons::Icon;
use mk_ui::{IconButton, ScrollArea};

use super::preview::blocks_text;
use crate::app::QuetzalApp;

const WIDTH: f32 = 620.0;

impl QuetzalApp {
    pub(super) fn render_help(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let blocks = self.typing.help.clone()?;
        let theme = self.theme;
        let c = theme.colors;
        let ty = theme.typography;
        let height = f32::from(window.viewport_size().height);
        // The first heading is the title of the sheet.
        let body = blocks_text(theme, &self.typing.help_selection, blocks.get(1..)?);
        let title: String = blocks
            .first()?
            .spans
            .iter()
            .map(|s| s.text.as_str())
            .collect();
        let header = div()
            .flex_none()
            .px(px(20.0))
            .py(px(12.0))
            .flex()
            .items_center()
            .border_b_1()
            .border_color(c.surface_4)
            .child(
                div()
                    .flex_1()
                    .text_size(px(ty.ui_size_xl))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                IconButton::new("help-close", &theme, Icon::Close)
                    .size(28.0)
                    .icon_size(12.0)
                    .tooltip("Cerrar (Esc)")
                    .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                        app.close_help(window, cx);
                    })),
            );
        let content = ScrollArea::new("help-scroll", &theme)
            .track_scroll(self.typing.help_scroll.clone())
            .flex_1()
            .min_h_0()
            .child(
                self.typing
                    .help_selection
                    .container("help-text", &theme)
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .px(px(20.0))
                    .pt(px(8.0))
                    .pb(px(24.0))
                    .text_size(px(ty.ui_size_body))
                    .line_height(px(ty.ui_size_body * 1.5))
                    .children(body),
            );
        let panel = div()
            .id("help")
            .occlude()
            .w(px(WIDTH))
            .max_w_full()
            .h(px((height - 80.0).max(240.0)))
            .flex()
            .flex_col()
            .rounded(px(14.0))
            .border_1()
            .border_color(c.surface_4)
            .bg(c.surface_1)
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(header)
            .child(content);
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .p(px(16.0))
                .bg(gpui::black().opacity(0.45))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|app, _, window, cx| {
                        app.close_help(window, cx);
                    }),
                )
                .child(panel)
                .into_any_element(),
        )
    }
}
