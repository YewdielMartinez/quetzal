//! A board, or what is selected of it, as PNG or SVG (`eco_export`, light colours). Pure but for
//! the atomic write; all of it runs off the UI thread.

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use eco_canvas::{ElementId, Scene};
use eco_export::{ExportError, ExportSize, FontSet, Options};

use super::rotated;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Pixels per scene unit: 1, 2 or 3.
    Png(u8),
    Svg,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png(_) => "png",
            Self::Svg => "svg",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub format: Format,
    /// Only these; `None` is the whole board.
    pub ids: Option<Vec<ElementId>>,
    pub background: bool,
    /// The board goes inside the picture, to be edited again.
    pub embed: bool,
}

impl Choice {
    fn options(&self) -> Options {
        let scale = match self.format {
            Format::Png(scale) => f64::from(scale),
            Format::Svg => 1.0,
        };
        Options {
            ids: self.ids.clone(),
            background: self.background,
            scale,
            ..Options::default()
        }
    }
}

/// The name the save dialog proposes.
pub fn default_name(board: &str, choice: &Choice) -> String {
    let part = if choice.ids.is_some() {
        " (selección)"
    } else {
        ""
    };
    format!("{board}{part}.{}", choice.format.extension())
}

/// The path the user gave, with the extension of the format.
pub fn with_extension(path: PathBuf, format: Format) -> PathBuf {
    let wanted = format.extension();
    if path
        .extension()
        .is_some_and(|x| x.eq_ignore_ascii_case(wanted))
    {
        return path;
    }
    let mut name = path.into_os_string();
    name.push(".");
    name.push(wanted);
    name.into()
}

fn fonts() -> Result<FontSet, String> {
    rotated::font_set().ok_or_else(|| "no se pudieron cargar las letras".into())
}

/// The pixels of a PNG at each scale.
pub fn sizes(scene: &Scene, choice: &Choice) -> Result<[ExportSize; 3], String> {
    let fonts = fonts()?;
    let at = |scale: f64| {
        let options = Options {
            scale,
            ..choice.options()
        };
        eco_export::export_size(scene, &fonts, &options).map_err(|e| e.to_string())
    };
    Ok([at(1.0)?, at(2.0)?, at(3.0)?])
}

/// The bytes of the file.
pub fn render(scene: &Scene, choice: &Choice) -> Result<Vec<u8>, String> {
    let fonts = fonts()?;
    let options = choice.options();
    let done: Result<Vec<u8>, ExportError> = match (choice.format, choice.embed) {
        (Format::Png(_), true) => eco_export::to_png_embedded(scene, &fonts, &options),
        (Format::Png(_), false) => eco_export::to_png(scene, &fonts, &options),
        (Format::Svg, true) => {
            eco_export::to_svg_embedded(scene, &fonts, &options).map(String::into_bytes)
        }
        (Format::Svg, false) => eco_export::to_svg(scene, &fonts, &options).map(String::into_bytes),
    };
    done.map_err(|e| e.to_string())
}

/// The picture for the clipboard: twice as large if it fits, with the background.
pub fn for_clipboard(scene: &Scene, ids: Option<Vec<ElementId>>) -> Result<Vec<u8>, String> {
    let mut choice = Choice {
        format: Format::Png(2),
        ids,
        background: true,
        embed: false,
    };
    render(scene, &choice).or_else(|_| {
        choice.format = Format::Png(1);
        render(scene, &choice)
    })
}

/// Replaces `path` whole or not at all.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{}.tmp", std::process::id()));
    let temp = PathBuf::from(name);
    let written = (|| {
        let mut file = fs::File::options()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)
    })();
    written.map_err(|e| {
        // Ours, and useless half written.
        let _ = fs::remove_file(&temp);
        e.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_canvas::{Command, Editor, Element, Kind, Rect};

    fn board() -> Scene {
        let mut editor = Editor::new(Scene::new(), 1);
        let boxed = |id: &str, x: f64| {
            let rect = Rect {
                x,
                y: 0.0,
                w: 100.0,
                h: 50.0,
            };
            Element::new(id.into(), Kind::Rectangle, rect)
        };
        editor
            .apply(Command::Add(vec![boxed("a", 0.0), boxed("b", 200.0)]))
            .unwrap();
        editor.into_scene()
    }

    fn choice(format: Format) -> Choice {
        Choice {
            format,
            ids: None,
            background: true,
            embed: true,
        }
    }

    #[test]
    fn names_say_the_format_and_the_selection() {
        let mut c = choice(Format::Png(2));
        assert_eq!(default_name("Mapa", &c), "Mapa.png");
        c.ids = Some(vec!["a".into()]);
        c.format = Format::Svg;
        assert_eq!(default_name("Mapa", &c), "Mapa (selección).svg");
        let path = |p: &str| with_extension(p.into(), Format::Svg);
        assert_eq!(path("C:/x/a.SVG"), PathBuf::from("C:/x/a.SVG"));
        assert_eq!(path("C:/x/a.v2"), PathBuf::from("C:/x/a.v2.svg"));
    }

    #[test]
    fn scales_selection_and_the_embedded_board() {
        let scene = board();
        let [one, two, _] = sizes(&scene, &choice(Format::Png(1))).unwrap();
        assert!(two.width.abs_diff(one.width * 2) <= 2 && two.height > one.height);
        let mut only = choice(Format::Png(1));
        only.ids = Some(vec!["a".into()]);
        assert!(sizes(&scene, &only).unwrap()[0].width < one.width);
        for format in [Format::Png(1), Format::Svg] {
            let bytes = render(&scene, &choice(format)).unwrap();
            assert!(eco_canvas::embedded_scene(&bytes)
                .unwrap()
                .contains("\"b\""));
            let plain = Choice {
                embed: false,
                ..choice(format)
            };
            let bytes = render(&scene, &plain).unwrap();
            assert!(eco_canvas::embedded_scene(&bytes).is_err());
        }
        assert!(render(&Scene::new(), &choice(Format::Svg)).is_err());
        assert!(for_clipboard(&scene, None).unwrap().starts_with(b"\x89PNG"));
    }

    #[test]
    fn writing_replaces_the_file_and_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.svg");
        write_atomic(&path, b"uno").unwrap();
        write_atomic(&path, b"dos").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"dos");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        assert!(write_atomic(&dir.path().join("no/a.svg"), b"x").is_err());
    }
}
