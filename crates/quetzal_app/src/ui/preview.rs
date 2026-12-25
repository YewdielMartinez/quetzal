//! The rendered note. Text is selectable and links are clickable.

use std::ops::Range;

use gpui::{
    div, prelude::*, px, AnyElement, Context, FontStyle, FontWeight, HighlightStyle, IntoElement,
    StrikethroughStyle, UnderlineStyle,
};
use mk_icons::{icon, Icon};
use mk_theme::Theme;
use mk_ui::selectable::{Gap, Segments, SelectableText, SelectionGroup};

use crate::app::QuetzalApp;
use crate::markdown::{Block, BlockKind, Span};

fn task_box(theme: &Theme, done: bool) -> AnyElement {
    let c = theme.colors;
    div()
        .mt(px(4.0))
        .size(px(13.0))
        .rounded(px(3.0))
        .flex()
        .items_center()
        .justify_center()
        .when(done, |d| {
            d.bg(c.accent).child(icon(Icon::Check, 9.0, c.on_accent))
        })
        .when(!done, |d| d.border_1().border_color(c.outline))
        .into_any_element()
}

struct Writer<'a> {
    theme: Theme,
    group: &'a SelectionGroup,
    segments: Segments,
}

impl Writer<'_> {
    fn text(&mut self, spans: &[Span], gap: Gap) -> SelectableText {
        let c = self.theme.colors;
        let mut text = String::new();
        let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        let mut links = Vec::new();
        for span in spans {
            let start = text.len();
            text.push_str(&span.text);
            let range = start..text.len();
            if range.is_empty() {
                continue;
            }
            let mut style = HighlightStyle::default();
            if span.bold {
                style.font_weight = Some(FontWeight::BOLD);
            }
            if span.italic {
                style.font_style = Some(FontStyle::Italic);
            }
            if span.code {
                style.background_color = Some(c.surface_4.into());
            }
            if span.strike {
                style.strikethrough = Some(StrikethroughStyle {
                    thickness: px(1.0),
                    color: None,
                });
            }
            if let Some(link) = &span.link {
                style.color = Some(c.accent.into());
                style.underline = Some(UnderlineStyle {
                    thickness: px(1.0),
                    ..Default::default()
                });
                links.push((range.clone(), link.url()));
            }
            if style != HighlightStyle::default() {
                highlights.push((range, style));
            }
        }
        let seg = self.segments.push(text.clone(), gap);
        SelectableText::new(self.group, seg, text)
            .with_highlights(highlights)
            .links(links)
    }

    fn block(&mut self, block: &Block) -> AnyElement {
        let theme = self.theme;
        let c = theme.colors;
        let ty = theme.typography;
        let body = match &block.kind {
            BlockKind::Rule => div().my(px(8.0)).h(px(1.0)).w_full().bg(c.outline_soft),
            BlockKind::Heading(level) => {
                let size = match level {
                    1 => ty.ui_size_display,
                    2 => ty.ui_size_xl,
                    3 => ty.ui_size_lg,
                    _ => ty.ui_size_body,
                };
                div()
                    .pt(px(8.0))
                    .text_size(px(size))
                    .line_height(px(size * 1.35))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.text(&block.spans, Gap::Block))
            }
            BlockKind::Code => div()
                .p(px(12.0))
                .rounded(px(8.0))
                .bg(c.surface_2)
                .font_family(ty.mono_family)
                .text_size(px(ty.mono_size))
                .child(self.text(&block.spans, Gap::Block)),
            BlockKind::Row { header } => {
                let mut row = div()
                    .flex()
                    .gap(px(12.0))
                    .px(px(10.0))
                    .py(px(4.0))
                    .rounded(px(6.0))
                    .when(*header, |d| {
                        d.bg(c.surface_3).font_weight(FontWeight::SEMIBOLD)
                    });
                for cell in &block.cells {
                    row = row.child(div().flex_1().min_w_0().child(self.text(cell, Gap::Block)));
                }
                row
            }
            // Where a board is not drawn, the link to it.
            BlockKind::Paragraph | BlockKind::Embed { .. } => {
                div().child(self.text(&block.spans, Gap::Block))
            }
        };
        let indent = 18.0 * block.depth.saturating_sub(1) as f32;
        let mut line = div().w_full().flex().gap(px(8.0)).pl(px(indent));
        if block.depth > 0 {
            let marker: Option<AnyElement> = block.marker.as_deref().map(|marker| {
                // Font glyphs for task boxes render as emoji, so they are drawn.
                match marker {
                    "☑" | "☐" => task_box(&theme, marker == "☑"),
                    other => div().child(other.to_string()).into_any_element(),
                }
            });
            line = line.child(
                div()
                    .flex_none()
                    .w(px(18.0))
                    .text_color(c.muted)
                    .children(marker),
            );
        }
        line = line.child(body.flex_1().min_w_0());
        if block.quote {
            line = line
                .px(px(12.0))
                .py(px(4.0))
                .rounded(px(6.0))
                .bg(c.surface_2)
                .text_color(c.muted);
        }
        line.into_any_element()
    }
}

/// The blocks as elements selectable as one text, for another sheet than the note's preview.
pub(super) fn blocks_text(
    theme: Theme,
    group: &SelectionGroup,
    blocks: &[Block],
) -> Vec<AnyElement> {
    let mut writer = Writer {
        theme,
        group,
        segments: Segments::new(),
    };
    let out = blocks.iter().map(|block| writer.block(block)).collect();
    group.set_segments(writer.segments);
    out
}

impl QuetzalApp {
    pub(super) fn render_preview(&self, title: &str, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let ty = theme.typography;
        let Some(tab) = self.tabs.active() else {
            return div().into_any_element();
        };
        let mut writer = Writer {
            theme,
            group: &self.selection,
            segments: Segments::new(),
        };
        let mut column = self
            .selection
            .container("preview-text", &theme)
            .w_full()
            .when(self.settings.editor.max_width > 0, |d| {
                d.max_w(px(self.settings.editor.max_width as f32))
            })
            .flex()
            .flex_col()
            .gap(px(8.0))
            .text_size(px(ty.ui_size_body))
            .line_height(px(ty.ui_size_body * 1.55));
        // Obsidian shows the name as the title unless the note starts with its own.
        let titled = tab
            .blocks
            .first()
            .is_some_and(|b| b.kind == BlockKind::Heading(1));
        if !titled {
            column = column.child(
                div()
                    .text_size(px(ty.ui_size_display))
                    .line_height(px(ty.ui_size_display * 1.35))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title.to_string()),
            );
        }
        for (index, block) in tab.blocks.iter().enumerate() {
            let drawn = match &block.kind {
                BlockKind::Embed { target, width } => self.embed_block(index, target, *width, cx),
                _ => None,
            };
            column = column.child(drawn.unwrap_or_else(|| writer.block(block)));
        }
        self.selection.set_segments(writer.segments);
        div()
            .w_full()
            .flex()
            .justify_center()
            .px(px(24.0))
            .pt(px(4.0))
            .pb(px(48.0))
            .child(column)
            .into_any_element()
    }
}
