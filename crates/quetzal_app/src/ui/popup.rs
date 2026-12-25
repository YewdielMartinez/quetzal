//! The autocomplete list, hung under (or over) the token being typed.

use gpui::{
    anchored, deferred, div, point, prelude::*, px, AnyElement, Context, Corner, FontWeight,
    HighlightStyle, IntoElement, MouseButton, SharedString, StyledText, Window,
};

use super::caption;
use crate::app::QuetzalApp;
use crate::complete::Kind;
use crate::icons::{self, AppIcon};

const WIDTH: f32 = 320.0;
const ROW_H: f32 = 28.0;
/// Padding, border and the caption above the rows.
const CHROME_H: f32 = 30.0;

impl QuetzalApp {
    pub(super) fn render_completion(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let active = self.active_editor(cx)?;
        let open = self.completion.as_mut().filter(|c| c.editor == active)?;
        // The position is that of the last painted frame: place it once more after this one.
        if !open.settled {
            open.settled = true;
            let app = cx.entity_id();
            window.on_next_frame(move |_, cx| cx.notify(app));
        }
        let slot = active.read(cx).offset_bounds(open.trigger.start)?;
        let theme = self.theme;
        let c = theme.colors;
        let height = CHROME_H + ROW_H * open.hits.len() as f32;
        let below = slot.bottom() + px(4.0);
        let fits = below + px(height) <= window.viewport_size().height;
        let (corner, y) = if fits {
            (Corner::TopLeft, below)
        } else {
            (Corner::BottomLeft, slot.top() - px(4.0))
        };
        let title = match open.trigger.kind {
            Kind::Note => "Enlazar nota",
            Kind::Tag => "Etiqueta",
            Kind::At => "Proyecto o tabla",
            Kind::Slash => "Insertar",
            Kind::Template => "Plantillas",
        };
        let mut list = div()
            .id("completion")
            .occlude()
            .w(px(WIDTH))
            .p(px(4.0))
            .flex()
            .flex_col()
            .rounded(px(10.0))
            .border_1()
            .border_color(c.surface_4)
            .bg(c.surface_2)
            .shadow_lg()
            .child(caption(&theme, title).px(px(8.0)).py(px(2.0)));
        for (row, (index, positions)) in open.hits.iter().enumerate() {
            let item = &open.items[*index];
            let marks = positions.iter().filter_map(|&at| {
                let len = item.label.get(at..)?.chars().next()?.len_utf8();
                let style = HighlightStyle {
                    color: Some(c.accent.into()),
                    font_weight: Some(FontWeight::SEMIBOLD),
                    ..Default::default()
                };
                Some((at..at + len, style))
            });
            let label = StyledText::new(SharedString::from(item.label.clone()))
                .with_highlights(marks.collect::<Vec<_>>());
            list = list.child(
                div()
                    .id(("completion-row", row))
                    .flex_none()
                    .h(px(ROW_H))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .rounded(px(6.0))
                    .cursor_pointer()
                    .when(row == open.selected, |d| d.bg(c.surface_4))
                    .hover(move |s| s.bg(c.surface_3))
                    .when(item.board, |d| {
                        d.child(icons::icon(AppIcon::Canvas, 14.0, c.muted))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(label),
                    )
                    .child(
                        div()
                            .flex_none()
                            .max_w(px(130.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(theme.typography.ui_size_xs))
                            .text_color(c.muted)
                            // What the `/` menu would write, as it looks in the note.
                            .when(open.trigger.kind == Kind::Slash, |d| {
                                d.font_family(theme.typography.mono_family)
                            })
                            .child(item.detail.clone()),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |app, _, window, cx| {
                            // The editor keeps the focus.
                            window.prevent_default();
                            cx.stop_propagation();
                            app.accept_completion(row, cx);
                        }),
                    ),
            );
        }
        Some(
            deferred(
                anchored()
                    .anchor(corner)
                    .position(point(slot.left(), y))
                    .snap_to_window_with_margin(px(8.0))
                    .child(list),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}
