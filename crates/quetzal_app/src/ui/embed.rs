//! A board inside the preview of a note.

use gpui::{div, prelude::*, px, AnyElement, ClickEvent, Context};

use crate::app::{Embed, QuetzalApp};
use crate::canvas::embed::BoardPicture;
use crate::icons::{self, AppIcon};

impl QuetzalApp {
    /// `None` while the link should show: a note, or not looked up yet.
    pub(super) fn embed_block(
        &self,
        index: usize,
        target: &str,
        width: Option<u32>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = self.theme;
        let c = theme.colors;
        let embed = self.embeds.shown.get(&(target.to_string(), width))?;
        let caption = |name: String| {
            div()
                .flex()
                .items_center()
                .gap(px(6.0))
                .text_size(px(theme.typography.ui_size_sm))
                .text_color(c.muted)
                .child(icons::icon(AppIcon::Canvas, 13.0, c.muted))
                .child(div().min_w_0().truncate().child(name))
        };
        let frame = div()
            .debug_selector(move || format!("embed-{index}"))
            .w_full()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .p(px(6.0))
            .rounded(px(12.0))
            .border_1()
            .border_color(c.surface_3)
            .when_some(width, |d, width| d.max_w(px(width as f32 + 14.0)));
        let note = |text: String| {
            div()
                .h(px(60.0))
                .flex()
                .items_center()
                .justify_center()
                .text_color(c.muted)
                .child(text)
        };
        let (path, frame) = match embed {
            Embed::Note => return None,
            Embed::Missing => {
                let text = format!("No encontrado: {target}");
                return Some(frame.child(note(text)).into_any_element());
            }
            Embed::Damaged { path, name, .. } => (
                path,
                frame
                    .child(note("No se pudo leer esta pizarra".into()))
                    .child(caption(name.clone())),
            ),
            Embed::Board {
                path,
                name,
                drawing,
                ..
            } => {
                let body = if drawing.borrow().is_empty() {
                    note("Pizarra vacía".into()).into_any_element()
                } else {
                    BoardPicture {
                        drawing: drawing.clone(),
                        theme,
                        width,
                        owner: cx.entity_id(),
                    }
                    .into_any_element()
                };
                (path, frame.child(body).child(caption(name.clone())))
            }
        };
        let path = path.clone();
        Some(
            frame
                .id(("embed", index))
                .cursor_pointer()
                .hover(move |s| s.border_color(c.accent))
                .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                    app.open_canvas(path.clone(), window, cx);
                }))
                .into_any_element(),
        )
    }
}
