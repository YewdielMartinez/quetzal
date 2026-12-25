//! Colours of the file, adapted to the theme only when they are shown.

// The transform and the lift are the export's too, so a dark export looks like the screen.
use eco_export::{darkened, HATCH_LIGHTNESS};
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

    /// The export has no `gpui`, so what it cannot share of this file is compared here.
    #[test]
    fn a_dark_export_paints_what_the_dark_screen_paints() {
        use eco_canvas::{Element, Kind, Rect, Scene};
        use eco_export::Options;

        let fonts = crate::canvas::rotated::font_set().unwrap();
        let theme = Theme::for_mode(Mode::Dark);
        let close = |shown: Option<Hsla>, written: &str| {
            let shown = Rgba::from(shown.unwrap());
            let written = parse(written).unwrap();
            let pairs = [shown.r, shown.g, shown.b].into_iter().zip(written);
            for (a, b) in pairs {
                assert!((a - b).abs() * 255.0 <= 1.0, "{shown:?} {written:?}");
            }
        };
        for color in [
            "#000000",
            "#ffffff",
            "#1e1e1e",
            "#e03131",
            "#2f9e44",
            "#1971c2",
            "#f08c00",
            "#ffc9c9",
            "#b2f2bb",
            "#a5d8ff",
            "#ffec99",
            "#868e96",
            "#123",
            "no es un color",
        ] {
            let palette = Palette::new(&theme, Some(color));
            let rect = Rect {
                x: 0.0,
                y: 0.0,
                w: 80.0,
                h: 40.0,
            };
            let mut shape = Element::new("a".into(), Kind::Rectangle, rect);
            shape.style.stroke_color = color.into();
            shape.style.background_color = color.into();
            shape.style.fill_style = eco_canvas::FillStyle::Hachure;
            let lost = Element::new("u".into(), Kind::Unknown, rect);
            let json = serde_json::json!({
                "type": "excalidraw",
                "elements": [shape.to_value(), lost.to_value()],
                "appState": { "viewBackgroundColor": color },
            });
            let scene = Scene::parse(&json.to_string()).unwrap();
            let options = Options {
                dark: true,
                ..Options::default()
            };
            let svg = eco_export::to_svg(&scene, &fonts, &options).unwrap();
            let after = |mark: &str, n: usize| {
                let rest = svg.split(mark).nth(n).unwrap();
                &rest[..7]
            };
            // The canvas, the hatch, the outline and the box of what cannot be shown.
            let paper = svg.split("<rect").nth(1).unwrap();
            let paper = paper.split("fill=\"").nth(1).unwrap();
            close(Some(palette.canvas), &paper[..7]);
            close(palette.hatch(color, 100.0), after("stroke=\"", 1));
            close(palette.resolve(color, 100.0), after("stroke=\"", 2));
            close(Some(palette.muted), after("stroke=\"", 3));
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
