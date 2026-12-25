//! Colours of the file, adapted to the theme only when they are shown.

use gpui::{Hsla, Rgba};
use mk_theme::{Mode, Theme};

/// What a mesh is painted with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    /// The element's stroke colour.
    Stroke,
    /// The element's background colour.
    Background,
    /// The lines of a hatched background.
    Hatch,
    /// The canvas behind everything: hollow arrowheads.
    Canvas,
    /// The theme's: boxes of what cannot be shown.
    Muted,
}

pub fn parse(text: &str) -> Option<[f32; 4]> {
    let text = text.trim();
    match text {
        "black" => return Some([0.0, 0.0, 0.0, 1.0]),
        "white" => return Some([1.0, 1.0, 1.0, 1.0]),
        _ => {}
    }
    let hex = text.strip_prefix('#')?;
    if !hex.is_ascii() {
        return None;
    }
    let short = matches!(hex.len(), 3 | 4);
    if !short && !matches!(hex.len(), 6 | 8) {
        return None;
    }
    let width = if short { 1 } else { 2 };
    let mut out = [0.0, 0.0, 0.0, 1.0];
    for (i, channel) in out.iter_mut().take(hex.len() / width).enumerate() {
        let part = &hex[i * width..(i + 1) * width];
        let value = u8::from_str_radix(part, 16).ok()?;
        let value = if short { value * 17 } else { value };
        *channel = f32::from(value) / 255.0;
    }
    Some(out)
}

/// Excalidraw's dark mode, `invert(93%) hue-rotate(180deg)`, as a colour transform.
fn darkened([r, g, b, a]: [f32; 4]) -> [f32; 4] {
    let [r, g, b] = [r, g, b].map(|c| 0.93 - 0.86 * c);
    let mix = |x: f32, y: f32, z: f32| (x * r + y * g + z * b).clamp(0.0, 1.0);
    [
        mix(-0.574, 1.43, 0.144),
        mix(0.426, 0.43, 0.144),
        mix(0.426, 1.43, -0.856),
        a,
    ]
}

const HATCH_LIGHTNESS: f32 = 0.38;

#[derive(Clone, Copy)]
pub struct Palette {
    pub mode: Mode,
    /// Behind the board.
    pub canvas: Hsla,
    pub muted: Hsla,
}

fn hsla([r, g, b, a]: [f32; 4]) -> Hsla {
    Rgba { r, g, b, a }.into()
}

impl Palette {
    /// `file` is `appState.viewBackgroundColor`.
    pub fn new(theme: &Theme, file: Option<&str>) -> Self {
        let paper = file
            .and_then(parse)
            .filter(|c| c[3] > 0.0)
            .unwrap_or([1.0; 4]);
        let white = paper.iter().all(|c| *c >= 0.999);
        let canvas = match theme.mode {
            Mode::Light => paper,
            Mode::Oled if white => [0.0, 0.0, 0.0, 1.0],
            Mode::Dark | Mode::Oled => darkened(paper),
        };
        Self {
            mode: theme.mode,
            canvas: hsla(canvas),
            muted: theme.colors.muted.into(),
        }
    }

    /// The lines of a hatched background: thin, so on dark themes a pale colour, which is
    /// darkened there, is lifted until it can be seen.
    pub fn hatch(&self, color: &str, opacity: f64) -> Option<Hsla> {
        let mut shown = self.resolve(color, opacity)?;
        if self.mode != Mode::Light {
            shown.l = shown.l.max(HATCH_LIGHTNESS);
        }
        Some(shown)
    }

    /// A colour of the file at `opacity` (0 to 100). `None` paints nothing.
    pub fn resolve(&self, color: &str, opacity: f64) -> Option<Hsla> {
        if color == "transparent" || color.is_empty() {
            return None;
        }
        // A colour that cannot be read still shows, as ink.
        let mut rgba = parse(color).unwrap_or([0.12, 0.12, 0.12, 1.0]);
        if self.mode != Mode::Light {
            rgba = darkened(rgba);
        }
        rgba[3] *= (opacity / 100.0).clamp(0.0, 1.0) as f32;
        (rgba[3] > 0.0).then(|| hsla(rgba))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_forms() {
        assert_eq!(parse("#fff"), Some([1.0; 4]));
        assert_eq!(parse("#000000"), Some([0.0, 0.0, 0.0, 1.0]));
        assert_eq!(
            parse("#ff000080").map(|c| (c[0], c[3] < 0.51)),
            Some((1.0, true))
        );
        for bad in ["transparent", "#ff", "#gggggg", "#ñññ", ""] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn dark_themes_adapt_without_losing_the_hue() {
        let light = Palette::new(&Theme::for_mode(Mode::Light), Some("#ffffff"));
        let dark = Palette::new(&Theme::for_mode(Mode::Dark), Some("#ffffff"));
        let oled = Palette::new(&Theme::for_mode(Mode::Oled), Some("#ffffff"));
        assert!(light.canvas.l > 0.99);
        assert!(dark.canvas.l < 0.1 && dark.canvas.l > 0.0);
        assert_eq!(oled.canvas.l, 0.0);
        let ink = |p: &Palette, c: &str| p.resolve(c, 100.0).map(Rgba::from);
        assert!(ink(&dark, "#1e1e1e").is_some_and(|c| c.r > 0.7));
        // Red stays red, only lighter.
        assert!(ink(&dark, "#e03131").is_some_and(|c| c.r > c.g && c.r > c.b));
        assert!(ink(&light, "#e03131").is_some_and(|c| (c.r - 224.0 / 255.0).abs() < 0.01));
        for pale in ["#ffec99", "#ffc9c9", "#b2f2bb", "#a5d8ff"] {
            for theme in [&dark, &oled] {
                let solid = theme.resolve(pale, 100.0).unwrap();
                let hatch = theme.hatch(pale, 100.0).unwrap();
                assert!(hatch.l >= HATCH_LIGHTNESS && hatch.l >= solid.l, "{pale}");
                assert_eq!(hatch.h, solid.h);
            }
            assert_eq!(light.hatch(pale, 100.0), light.resolve(pale, 100.0));
        }
        assert_eq!(light.resolve("transparent", 100.0), None);
        assert_eq!(light.resolve("#000", 0.0), None);
        assert_eq!(light.resolve("#000", 50.0).map(|c| c.a), Some(0.5));
    }
}
