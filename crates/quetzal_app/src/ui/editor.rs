//! The editor's layout. With wrapping and no line numbers the field scrolls itself. A gutter or
//! unwrapped lines need the positions of the text, so then the field gets its whole height and
//! the scrolling (following the caret) is done here.

use std::ops::Range;

use gpui::{
    div, font, point, prelude::*, px, AnyElement, Context, Div, IntoElement, MouseButton,
    SharedString, Stateful, TextRun, Window,
};

use crate::app::QuetzalApp;
use mk_theme::fonts;
use mk_ui::text_field::text_runs;

/// Space around the editor.
const PAD: f32 = 12.0;

/// The line and the offset inside it of byte `caret`, given each line's length.
fn caret_line(lengths: impl Iterator<Item = usize>, caret: usize) -> (usize, usize) {
    let mut start = 0;
    let mut last = (0, 0);
    for (index, len) in lengths.enumerate() {
        last = (index, caret.saturating_sub(start).min(len));
        if caret <= start + len {
            break;
        }
        start += len + 1;
    }
    last
}

/// The scroll position (distance from the start) that keeps `item` inside the view.
fn reveal(scroll: f32, item: Range<f32>, view: f32) -> f32 {
    if item.start < scroll {
        item.start
    } else if item.end > scroll + view {
        item.end - view
    } else {
        scroll
    }
}

impl QuetzalApp {
    /// Checkboxes and Ctrl+click on links, and hiding the floating controls while selecting.
    /// It hears the press after the field has placed the caret.
    pub(super) fn clickable(&self, area: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        area.on_mouse_down(
            MouseButton::Left,
            cx.listener(|app, event, window, cx| app.editor_pressed(event, window, cx)),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|app, _, _, cx| app.editor_released(cx)),
        )
        .on_mouse_up_out(
            MouseButton::Left,
            cx.listener(|app, _, _, cx| app.editor_released(cx)),
        )
    }

    /// The editor of the active note in a column `width` by `height`.
    pub(super) fn render_editor(
        &mut self,
        width: f32,
        height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(tab) = self.tabs.active() else {
            return div().into_any_element();
        };
        let editor = tab.editor.clone();
        let popup = self.render_completion(window, cx);
        let floating = self.render_floating(window, cx);
        let prefs = self.settings.editor.clone();
        let line_h = prefs.line_px();
        let visible = (height / line_h).floor().max(3.0) as usize;
        let max_width = (prefs.max_width > 0).then_some(prefs.max_width as f32);
        let column = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .px(px(PAD))
            .pt(px(4.0))
            .flex()
            .justify_center()
            .children(popup)
            .children(floating);

        if prefs.wrap && !prefs.line_numbers {
            editor.update(cx, |field, _| field.set_lines(visible, visible));
            return column
                .child(
                    self.clickable(div().id("editor-wrap"), cx)
                        .w_full()
                        .when_some(max_width, |d, w| d.max_w(px(w)))
                        .child(editor),
                )
                .into_any_element();
        }

        let text: SharedString = editor.read(cx).text().to_string().into();
        let caret = editor.read(cx).caret();
        let count = text.split('\n').count();
        let digits = count.to_string().len().max(2) as f32;
        let size = prefs.font_size as f32;
        let gutter = if prefs.line_numbers {
            digits * size * 0.62 + 16.0
        } else {
            0.0
        };
        let view_w = (width - 2.0 * PAD - gutter)
            .min(max_width.unwrap_or(f32::MAX))
            .max(80.0);
        let view_h = visible as f32 * line_h;
        // Shaped as the field shapes it, so the rows match.
        let run = TextRun {
            len: text.len(),
            font: font(fonts::resolve(&prefs.font, fonts::MONO_FAMILY)),
            color: self.theme.colors.text.into(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = text_runs(text.len(), &run, None, editor.read(cx).highlights());
        let lines = window
            .text_system()
            .shape_text(text, px(size), &runs, prefs.wrap.then(|| px(view_w)), None)
            .map(|l| l.into_vec())
            .unwrap_or_default();
        let mut rows = Vec::with_capacity(lines.len());
        let mut total = 0;
        for line in &lines {
            rows.push(total);
            total += line.wrap_boundaries().len() + 1;
        }
        let content_w = if prefs.wrap {
            view_w
        } else {
            lines
                .iter()
                .map(|l| f32::from(l.width()) + 8.0)
                .fold(view_w, f32::max)
        };
        let content_h = (total as f32 * line_h).max(view_h);

        let handle = self.editor_scroll.clone();
        let offset = handle.offset();
        let mut x = (-f32::from(offset.x)).clamp(0.0, content_w - view_w);
        let mut y = (-f32::from(offset.y)).clamp(0.0, content_h - view_h);
        if self.last_caret != Some(caret) {
            self.last_caret = Some(caret);
            let (index, local) = caret_line(lines.iter().map(|l| l.len()), caret);
            if let Some(line) = lines.get(index) {
                let at = line
                    .position_for_index(local, px(line_h))
                    .unwrap_or_default();
                let top = rows[index] as f32 * line_h + f32::from(at.y);
                y = reveal(y, top..top + line_h, view_h);
                x = reveal(x, f32::from(at.x)..f32::from(at.x) + 8.0, view_w).max(0.0);
                handle.set_offset(point(px(-x), px(-y)));
            }
        }

        editor.update(cx, |field, _| field.set_lines(visible, 1_000_000));
        let numbers = prefs.line_numbers.then(|| {
            let first = rows.partition_point(|r| (*r as f32) * line_h < y - line_h * 50.0);
            div()
                .relative()
                .flex_none()
                .w(px(gutter))
                .h(px(view_h))
                .overflow_hidden()
                .font_family(self.theme.typography.mono_family)
                .text_size(px(size))
                .line_height(px(line_h))
                .text_color(self.theme.colors.outline)
                .children(
                    rows.iter()
                        .enumerate()
                        .skip(first)
                        .take_while(|(_, r)| (**r as f32) * line_h < y + view_h)
                        .map(|(index, row)| {
                            div()
                                .absolute()
                                .top(px(*row as f32 * line_h - y))
                                .right(px(12.0))
                                .child((index + 1).to_string())
                        }),
                )
        });
        column
            .children(numbers)
            .child(
                self.clickable(div().id("editor-scroll"), cx)
                    .flex_none()
                    .w(px(view_w))
                    .h(px(view_h))
                    .overflow_scroll()
                    .track_scroll(&handle)
                    .child(div().w(px(content_w)).child(editor)),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caret_positions_and_reveal() {
        let lengths = || [3, 0, 2].into_iter();
        assert_eq!(caret_line(lengths(), 3), (0, 3));
        assert_eq!(caret_line(lengths(), 4), (1, 0));
        assert_eq!(caret_line(lengths(), 7), (2, 2));
        assert_eq!(caret_line(lengths(), 99), (2, 2));
        assert_eq!(reveal(10.0, 0.0..5.0, 100.0), 0.0);
        assert_eq!(reveal(0.0, 100.0..120.0, 100.0), 20.0);
        assert_eq!(reveal(5.0, 10.0..20.0, 100.0), 5.0);
    }
}
