//! Where the lines of a text go. The file already holds them wrapped.

use eco_canvas::{TextAlign, VerticalAlign};
use gpui::{font, px, Font, Hsla, ShapedLine, SharedString, TextRun, Window};
use mk_theme::Theme;

/// The hand written font, embedded by `main`.
pub const HAND: &str = "Excalifont";
const MAX_FONT_PX: f32 = 600.0;

/// Excalidraw's `fontFamily`: 1 (Virgil) and 5 (Excalifont) are hand written, 3 and 8 are code.
pub fn face(theme: &Theme, family: u32) -> Font {
    font(family_name(theme, family))
}

pub fn family_name(theme: &Theme, family: u32) -> &'static str {
    match family {
        1 | 5 => HAND,
        3 | 8 => theme.typography.mono_family,
        _ => theme.typography.ui_family,
    }
}

/// The lines of a text as they are painted.
pub fn lines(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split('\n')
        .map(|line| line.trim_end_matches('\r').replace('\t', "    "))
}

/// Keeps the number of glyph sizes in gpui's atlas small while zooming.
pub fn quantize(size: f32) -> f32 {
    if size <= 24.0 {
        (size * 2.0).round() / 2.0
    } else if size <= 48.0 {
        size.round()
    } else {
        let step = 1.04_f32;
        step.powf((size.ln() / step.ln()).round()).min(MAX_FONT_PX)
    }
}

/// Where a line of `width` starts in a box.
pub fn line_x(align: TextAlign, box_x: f32, box_w: f32, width: f32) -> f32 {
    match align {
        TextAlign::Left => box_x,
        TextAlign::Center => box_x + (box_w - width) / 2.0,
        TextAlign::Right => box_x + box_w - width,
    }
}

/// Where the first line starts in a box.
pub fn block_y(vertical: VerticalAlign, box_y: f32, box_h: f32, block: f32) -> f32 {
    match vertical {
        VerticalAlign::Top => box_y,
        VerticalAlign::Middle => box_y + (box_h - block) / 2.0,
        VerticalAlign::Bottom => box_y + box_h - block,
    }
}

pub fn shape(window: &Window, line: String, font: Font, size: f32, color: Hsla) -> ShapedLine {
    let line = SharedString::from(line);
    let run = TextRun {
        len: line.len(),
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(line, px(size), &[run], None)
}

/// The width of one line in the units of `size`: what `fit` measures with.
pub fn width(window: &Window, theme: &Theme, line: &str, family: u32, size: f64) -> f64 {
    let line: String = line.chars().filter(|c| !c.is_control()).collect();
    let font = face(theme, family);
    f64::from(f32::from(
        shape(window, line, font, size as f32, gpui::black()).width,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mk_theme::Mode;

    #[test]
    fn alignment_inside_the_box() {
        assert_eq!(line_x(TextAlign::Left, 10.0, 100.0, 40.0), 10.0);
        assert_eq!(line_x(TextAlign::Center, 10.0, 100.0, 40.0), 40.0);
        assert_eq!(line_x(TextAlign::Right, 10.0, 100.0, 40.0), 70.0);
        assert_eq!(block_y(VerticalAlign::Middle, 0.0, 100.0, 50.0), 25.0);
        assert_eq!(block_y(VerticalAlign::Bottom, 0.0, 100.0, 50.0), 50.0);
    }

    #[test]
    fn families_lines_and_sizes() {
        let theme = Theme::for_mode(Mode::Light);
        for hand in [1, 5] {
            assert_eq!(face(&theme, hand).family.as_ref(), HAND);
        }
        assert_eq!(
            face(&theme, 3).family.as_ref(),
            theme.typography.mono_family
        );
        assert_eq!(face(&theme, 2).family.as_ref(), theme.typography.ui_family);
        assert_eq!(lines("a\r\n\tb").collect::<Vec<_>>(), ["a", "    b"]);
        assert_eq!(quantize(20.1), 20.0);
        assert!((quantize(100.0) - 100.0).abs() < 3.0);
        assert_eq!(quantize(100_000.0), MAX_FONT_PX);
    }
}
