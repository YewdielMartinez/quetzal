//! The links of elements, and the card: which text may be opened at all, and what a card is made
//! of. The card format is `quetzal_vault`'s (see its `boards.rs`).

use std::collections::HashSet;

use eco_canvas::{
    Element, ElementId, FillStyle, Kind, Point, Rect, Roundness, Scene, Text, TextAlign,
    VerticalAlign,
};
use eco_link::LinkUri;
use serde_json::json;

use super::fit::{self, Measure};

/// Longer than this is not a link anyone wrote.
const MAX_LINK: usize = 2000;
/// The size of a new card; it grows with a long title.
pub const CARD_W: f64 = 260.0;
pub const CARD_H: f64 = 72.0;
pub const FONT_SIZE: f64 = 16.0;

/// `link` as it may be opened: a `[[name]]`, an `http`/`https` address or a link of the apps.
/// `None` for anything else: files, `file:`, `javascript:`, UNC paths.
pub fn allowed(link: &str) -> Option<&str> {
    let link = link.trim();
    if link.is_empty() || link.len() > MAX_LINK || link.chars().any(char::is_control) {
        return None;
    }
    if let Some(name) = link.strip_prefix("[[").and_then(|l| l.strip_suffix("]]")) {
        let plain = !name.trim().is_empty() && !name.contains(['[', ']']);
        // A name, never a path out of the folders or an address in disguise.
        let inside = !name.contains(':')
            && !name.starts_with(['/', '\\'])
            && !name.split(['/', '\\']).any(|p| p == "..");
        return (plain && inside).then_some(link);
    }
    let scheme = link.split_once("://")?.0.to_ascii_lowercase();
    let good = match scheme.as_str() {
        "http" | "https" => {
            let host = &link[scheme.len() + 3..];
            !host.is_empty()
                && !host.starts_with(['/', '\\', '?', '#'])
                && !link.chars().any(|c| c.is_whitespace() || c == '\\')
        }
        "quetzal" | "dronte" | "selachi" => {
            // Quetzal's own `?project=` is not part of the shared syntax.
            let base = link.split_once('?').map_or(link, |(base, _)| base);
            link.parse::<LinkUri>().is_ok() || base.parse::<LinkUri>().is_ok()
        }
        _ => false,
    };
    good.then_some(link)
}

/// The link of an element, when it may be opened.
pub fn of(element: &Element) -> Option<&str> {
    element.link.as_deref().and_then(allowed)
}

/// A card: a rectangle with a link, marked as one in `customData`.
pub fn is_card(element: &Element) -> bool {
    matches!(element.kind, Kind::Rectangle)
        && of(element).is_some()
        && element
            .custom_data()
            .is_some_and(|d| d["quetzal"]["card"].is_number())
}

/// The element a link belongs to: `id` itself, or what holds it when it is a bound text.
pub fn holder<'a>(scene: &'a Scene, id: &ElementId) -> Option<&'a Element> {
    let element = scene.get(id)?;
    if let Kind::Text(t) = &element.kind {
        if let Some(container) = t.container.as_ref().and_then(|c| scene.get(c)) {
            return Some(container);
        }
    }
    Some(element)
}

/// The link of an element whose target shows on the board: a card's, or the one of a shape that
/// may lead to a task.
pub fn live(element: &Element) -> Option<&str> {
    element.link.as_ref()?;
    let link = of(element)?;
    let task = link.starts_with("quetzal://task/") || link.starts_with("[[");
    (task || is_card(element)).then_some(link)
}

/// The [`live`] links of a board, each once.
pub fn live_links(scene: &Scene) -> Vec<String> {
    let mut seen = HashSet::new();
    scene
        .elements()
        .iter()
        .filter_map(|e| live(e))
        .filter(|l| seen.insert(*l))
        .map(str::to_owned)
        .collect()
}

/// What a new card is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewCard {
    pub link: String,
    /// `note`, `task`, `plan`, `document` or `board`.
    pub kind: &'static str,
    pub title: String,
}

/// The rectangle and its bound text, centred on `at`, ready for `Command::Add`.
pub fn elements(
    card: &NewCard,
    ids: [ElementId; 2],
    seeds: [u32; 2],
    at: Point,
    measure: Measure,
) -> Option<Vec<Element>> {
    let [frame_id, text_id] = ids;
    let mut words = Text {
        font_size: FONT_SIZE,
        font_family: 2,
        align: TextAlign::Center,
        vertical: VerticalAlign::Middle,
        container: Some(frame_id.clone()),
        ..Text::new("")
    };
    let title: String = card.title.chars().filter(|c| !c.is_control()).collect();
    let room = CARD_W - 24.0;
    words.text = fit::wrap(&title, room, |line| measure(line, 2, FONT_SIZE));
    words.original = title;
    let height = words.text.split('\n').count() as f64 * FONT_SIZE * words.line_height;
    let rect = Rect {
        x: (at[0] - CARD_W / 2.0).round(),
        y: (at[1] - CARD_H / 2.0).round(),
        w: CARD_W,
        h: CARD_H.max((height + 24.0).ceil()),
    };
    let text_rect = Rect {
        x: rect.x + 12.0,
        y: rect.y + (rect.h - height) / 2.0,
        w: room,
        h: height,
    };
    let mut frame = Element::new(frame_id, Kind::Rectangle, rect);
    frame.seed = seeds[0];
    frame.style.roughness = 0.0;
    frame.style.stroke_width = 1.0;
    frame.style.stroke_color = "#ced4da".into();
    frame.style.background_color = "#ffffff".into();
    frame.style.fill_style = FillStyle::Solid;
    frame.style.roundness = Some(Roundness {
        kind: 3,
        value: None,
    });
    frame.link = Some(card.link.clone());
    let mut value = frame.to_value();
    value["customData"] = json!({"quetzal": {"card": 1, "kind": card.kind}});
    let frame = Element::from_value(value)?;
    let mut text = Element::new(text_id, Kind::Text(words), text_rect);
    text.seed = seeds[1];
    text.style.roughness = 0.0;
    Some(vec![frame, text])
}

#[cfg(test)]
mod tests {
    use super::*;
    use eco_canvas::{Command, Editor};

    #[test]
    fn only_web_and_app_links_and_names_open() {
        for good in [
            "http://a.b/c?d=1#e",
            " https://ejemplo.org ",
            "quetzal://note/Notas/Idea.md",
            "quetzal://note/Idea.md?project=demo",
            "quetzal://canvas/Pizarras/Mapa.excalidraw",
            "quetzal://task/t-abc123",
            "dronte://table/c/db/t",
            "selachi://chat/1",
            "[[Mi nota]]",
            "[[carpeta/Nota|alias]]",
        ] {
            assert!(allowed(good).is_some(), "{good}");
        }
        for bad in [
            "",
            "javascript:alert(1)",
            "javascript://x",
            "file:///C:/Windows/notepad.exe",
            "file://servidor/x",
            "\\\\servidor\\recurso\\x.exe",
            "//servidor/x",
            "C:\\Windows\\notepad.exe",
            "mailto:a@b.c",
            "vscode://file/x",
            "ms-settings:defaultapps",
            "http://",
            "http:///etc",
            "https://a b",
            "https://a.b\\c",
            "https://a.b\n",
            "quetzal://canvas/../../x",
            "quetzal://nada/x",
            "[[\\\\servidor\\x]]",
            "[[../../x]]",
            "[[C:/x]]",
            "[[file:x]]",
            "[[]]",
        ] {
            // A trailing line break is trimmed away, not an attack.
            let expected = bad == "https://a.b\n";
            assert_eq!(allowed(bad).is_some(), expected, "{bad:?}");
        }
    }

    #[test]
    fn a_new_card_is_the_documented_format() {
        let card = NewCard {
            link: "quetzal://note/Idea.md".into(),
            kind: "note",
            title: "Una idea con un título bastante largo que no cabe en una línea".into(),
        };
        let measure = |line: &str, _: u32, size: f64| line.chars().count() as f64 * size * 0.5;
        let made = elements(
            &card,
            ["a".into(), "b".into()],
            [1, 2],
            [0.0, 0.0],
            &measure,
        );
        let mut editor = Editor::new(Scene::new(), 1);
        editor.apply(Command::Add(made.unwrap())).unwrap();
        let scene = Scene::parse(&editor.scene().to_json()).unwrap();
        let [frame, text] = scene.elements() else {
            panic!("two elements");
        };
        assert!(is_card(frame));
        let value = frame.to_value();
        assert_eq!(value["customData"]["quetzal"]["kind"], "note");
        assert_eq!(value["link"], "quetzal://note/Idea.md");
        assert_eq!(value["boundElements"][0]["id"], "b");
        let Kind::Text(words) = &text.kind else {
            panic!("text");
        };
        assert!(words.text.contains('\n') && words.original == card.title);
        assert!(text.aabb().h <= frame.aabb().h);
        assert_eq!(live_links(&scene), [card.link]);
        assert_eq!(holder(&scene, &text.id).map(|e| &e.id), Some(&frame.id));
    }
}
