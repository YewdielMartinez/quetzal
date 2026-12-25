//! The controls that float by the text: the format bar over a selection, and rows and columns
//! when the caret is in a table. They never take the focus.

use gpui::{
    anchored, deferred, div, point, prelude::*, px, AnyElement, Context, Corner, Focusable as _,
    IntoElement, MouseButton, Pixels, Point, Window,
};
use mk_icons::{icon, Icon};
use mk_ui::Tooltip;

use crate::app::{QuetzalApp, TableAction};
use crate::format_ops::{self, Format};
use crate::icons::{self, AppIcon};

const BUTTON: f32 = 28.0;
const BAR_H: f32 = BUTTON + 10.0;
/// Below this there is no room over the text: title bar, tabs and note header.
const TOP: f32 = 80.0;

fn label(format: Format) -> &'static str {
    match format {
        Format::Bold => "Negrita (Ctrl+B)",
        Format::Italic => "Cursiva (Ctrl+I)",
        Format::Code => "Código",
        Format::Heading => "Título",
        Format::Link => "Enlace (Ctrl+K)",
        Format::List => "Lista (Ctrl+Shift+7)",
        Format::Task => "Tarea",
    }
}

impl QuetzalApp {
    pub(super) fn render_floating(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let editor = self.writable_editor()?;
        if self.completion.is_some()
            || self.palette.is_some()
            || self.dialog.is_some()
            || self.typing.help.is_some()
            || self.typing.pressed
            || !editor.focus_handle(cx).is_focused(window)
        {
            return None;
        }
        let field = editor.read(cx);
        let (text, selection) = (field.text(), field.selection());
        let table = if selection.is_empty() {
            Some(format_ops::table_at(text, field.caret())?)
        } else {
            if !self.settings.editor.helps.format_bar {
                return None;
            }
            None
        };
        let span = table.clone().unwrap_or_else(|| selection.clone());
        let (from, to) = (
            field.offset_bounds(span.start),
            field.offset_bounds(span.end),
        );
        // The positions are those of the last painted frame: place again until they hold.
        let here = |b: Option<gpui::Bounds<Pixels>>| b.map_or_else(Point::default, |b| b.origin);
        let key = (span, text.len(), here(from), here(to));
        if self.typing.placed.as_ref() != Some(&key) {
            self.typing.placed = Some(key);
            let app = cx.entity_id();
            window.on_next_frame(move |_, cx| cx.notify(app));
        }
        let (from, to) = (from?, to?);
        // Scrolled out of sight.
        if to.bottom() < px(TOP) || from.top() > window.viewport_size().height {
            return None;
        }
        // Over the first line, else under the last one: never on the text itself.
        let above = from.top() - px(BAR_H + 6.0) >= px(TOP - BAR_H);
        let (corner, at) = if above {
            (Corner::BottomLeft, point(from.left(), from.top() - px(6.0)))
        } else {
            (
                Corner::TopLeft,
                point(from.left().min(to.left()), to.bottom() + px(6.0)),
            )
        };
        let content = match table {
            Some(_) => self.table_controls(cx),
            None => self.format_bar(text_and_selection(&editor, cx), cx),
        };
        Some(
            deferred(
                anchored()
                    .anchor(corner)
                    .position(at)
                    .snap_to_window_with_margin(px(8.0))
                    .child(content),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    fn floating_box(&self, id: &'static str) -> gpui::Stateful<gpui::Div> {
        let c = self.theme.colors;
        div()
            .id(id)
            .occlude()
            .p(px(4.0))
            .flex()
            .items_center()
            .gap(px(2.0))
            .rounded(px(10.0))
            .border_1()
            .border_color(c.surface_4)
            .bg(c.surface_2)
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                // The editor keeps the focus and the selection.
                window.prevent_default();
                cx.stop_propagation();
            })
    }

    fn format_bar(
        &self,
        (text, selection): (String, std::ops::Range<usize>),
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = self.theme;
        let c = theme.colors;
        let mut bar = self.floating_box("format-bar");
        for (index, format) in Format::ALL.into_iter().enumerate() {
            let active = format_ops::is_active(&text, selection.clone(), format);
            let color = if active { c.accent } else { c.text };
            let glyph = match format {
                Format::Bold => icons::icon(AppIcon::Bold, 16.0, color),
                Format::Italic => icons::icon(AppIcon::Italic, 16.0, color),
                Format::Code => icons::icon(AppIcon::InlineCode, 16.0, color),
                Format::Heading => icons::icon(AppIcon::Heading, 16.0, color),
                Format::Link => icon(Icon::Link, 15.0, color),
                Format::List => icon(Icon::List, 15.0, color),
                Format::Task => icons::icon(AppIcon::Checklist, 16.0, color),
            };
            bar = bar.child(
                div()
                    .id(("format", index))
                    .size(px(BUTTON))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(7.0))
                    .cursor_pointer()
                    .when(active, |d| d.bg(c.surface_4))
                    .hover(move |s| s.bg(c.surface_3))
                    .tooltip(Tooltip::text(&theme, label(format)))
                    .child(glyph)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.format_selection(format, cx);
                    })),
            );
        }
        bar.into_any_element()
    }

    fn table_controls(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let c = theme.colors;
        let actions = [
            (TableAction::AddRow, "Fila"),
            (TableAction::AddColumn, "Columna"),
            (TableAction::RemoveRow, "Quitar fila"),
            (TableAction::RemoveColumn, "Quitar columna"),
        ];
        let mut bar = self.floating_box("table-controls");
        for (index, (action, name)) in actions.into_iter().enumerate() {
            let glyph = match action {
                TableAction::AddRow => icons::icon(AppIcon::TableAddRow, 16.0, c.text),
                TableAction::AddColumn => icons::icon(AppIcon::TableAddColumn, 16.0, c.text),
                _ => icon(Icon::Trash, 13.0, c.muted),
            };
            bar = bar.child(
                div()
                    .id(("table-action", index))
                    .h(px(BUTTON))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .rounded(px(7.0))
                    .cursor_pointer()
                    .text_size(px(theme.typography.ui_size_sm))
                    .hover(move |s| s.bg(c.surface_3))
                    .child(glyph)
                    .child(name)
                    .on_click(cx.listener(move |app, _, _, cx| app.table_action(action, cx))),
            );
        }
        bar.into_any_element()
    }
}

fn text_and_selection(
    editor: &gpui::Entity<mk_ui::TextField>,
    cx: &gpui::App,
) -> (String, std::ops::Range<usize>) {
    let field = editor.read(cx);
    (field.text().to_string(), field.selection())
}
