//! The floating tools of the board: what draws, Limpio or A mano, undo and redo.

use gpui::{div, prelude::*, px, AnyElement, ClickEvent, Context, Div, ElementId, Hsla, Stateful};
use mk_ui::Tooltip;

use crate::canvas::tool::Tool;
use crate::canvas::{CanvasEvent, CanvasView};
use crate::icons::{self, AppIcon};
use crate::settings::CanvasStroke;

const BUTTON: f32 = 30.0;

impl CanvasView {
    fn tool_button(
        &self,
        id: &'static str,
        icon: AppIcon,
        tooltip: &'static str,
        chosen: bool,
        enabled: bool,
    ) -> Stateful<Div> {
        let theme = self.theme();
        let c = theme.colors;
        let color: Hsla = match (chosen, enabled) {
            (true, _) => c.accent.into(),
            (false, true) => c.text.into(),
            (false, false) => Hsla::from(c.muted).alpha(0.4),
        };
        div()
            .id(ElementId::from(id))
            .debug_selector(move || id.into())
            .relative()
            .flex_none()
            .size(px(BUTTON))
            .rounded(px(9.0))
            .flex()
            .items_center()
            .justify_center()
            .when(chosen, |d| d.bg(c.surface_3))
            .when(enabled, |d| {
                d.cursor_pointer().hover(move |s| s.bg(c.surface_3))
            })
            .tooltip(Tooltip::text(&theme, tooltip))
            .child(icons::icon(icon, 16.0, color))
    }

    pub(crate) fn toolbar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme();
        let c = theme.colors;
        let (tool, locked, pen) = (self.tool(), self.tool_locked(), self.pen());
        let separator = || {
            div()
                .flex_none()
                .w(px(1.0))
                .h(px(18.0))
                .mx(px(3.0))
                .bg(c.surface_3)
        };
        let group = || {
            div()
                .flex()
                .flex_wrap()
                .justify_center()
                .items_center()
                .max_w_full()
                .gap(px(1.0))
        };
        let tools = Tool::ALL.into_iter().map(|t| {
            let chosen = t == tool;
            self.tool_button(t.id(), t.icon(), t.tooltip(), chosen, true)
                // A small bar: this tool stays after drawing.
                .when(chosen && locked, |d| {
                    d.child(
                        div()
                            .debug_selector(|| "tool-locked".into())
                            .absolute()
                            .bottom(px(2.0))
                            .left(px(BUTTON / 2.0 - 6.0))
                            .w(px(12.0))
                            .h(px(2.0))
                            .rounded(px(1.0))
                            .bg(c.accent),
                    )
                })
                .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                    view.set_tool(t, event.click_count() >= 2, cx);
                    // The keys stay with the board.
                    window.focus(&view.focus);
                }))
                .into_any_element()
        });
        let mut tools: Vec<AnyElement> = tools.collect();
        // Not a drawing tool: it asks what the card is about.
        let card = self
            .tool_button(
                "tool-card",
                AppIcon::ToolCard,
                "Tarjeta de nota, tarea o pizarra (@)",
                false,
                true,
            )
            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                window.focus(&view.focus);
                view.settle(cx);
                let middle = view.middle();
                cx.emit(CanvasEvent::PickCard(middle));
            }));
        let picture = self
            .tool_button(
                "tool-image",
                AppIcon::ToolImage,
                "Insertar imagen (9)",
                false,
                true,
            )
            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                window.focus(&view.focus);
                view.pick_images(window, cx);
            }));
        // Before the eraser.
        let eraser = tools.len().saturating_sub(1);
        tools.insert(eraser, picture.into_any_element());
        tools.insert(eraser + 1, card.into_any_element());
        let strokes: Vec<AnyElement> = [
            (
                CanvasStroke::Clean,
                "stroke-clean",
                AppIcon::StrokeClean,
                "Trazo limpio",
            ),
            (
                CanvasStroke::Hand,
                "stroke-hand",
                AppIcon::StrokeHand,
                "Trazo a mano",
            ),
        ]
        .into_iter()
        .map(|(stroke, id, icon, tip)| {
            self.tool_button(id, icon, tip, stroke == pen, true)
                .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                    view.set_pen(stroke, window, cx);
                    window.focus(&view.focus);
                }))
                .into_any_element()
        })
        .collect();
        let undo = self
            .tool_button(
                "canvas-undo",
                AppIcon::Undo,
                "Deshacer (Ctrl+Z)",
                false,
                self.can_undo(),
            )
            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                view.undo(cx);
                window.focus(&view.focus);
            }));
        let redo = self
            .tool_button(
                "canvas-redo",
                AppIcon::Redo,
                "Rehacer (Ctrl+Mayús+Z o Ctrl+Y)",
                false,
                self.can_redo(),
            )
            .on_click(cx.listener(|view, _: &ClickEvent, window, cx| {
                view.redo(cx);
                window.focus(&view.focus);
            }));
        div()
            .flex_none()
            .w_full()
            .px(px(8.0))
            .flex()
            .justify_center()
            .child(
                div()
                    .debug_selector(|| "canvas-toolbar".into())
                    .occlude()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .items_center()
                    .max_w_full()
                    .gap(px(1.0))
                    .p(px(4.0))
                    .rounded(px(13.0))
                    .bg(c.surface_2)
                    .border_1()
                    .border_color(c.surface_3)
                    .shadow_md()
                    // Two blocks, so a narrow canvas breaks between them.
                    .child(group().children(tools))
                    .child(
                        group()
                            .child(separator())
                            .children(strokes)
                            .child(separator())
                            .child(undo)
                            .child(redo),
                    ),
            )
            .into_any_element()
    }
}
