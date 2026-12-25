use eco_canvas::{Command, Editor, Linear, Rect, Text};
use serde_json::json;

use super::*;

fn rect(x: f64, y: f64) -> Rect {
    Rect {
        x,
        y,
        w: 100.0,
        h: 60.0,
    }
}

fn boxed(id: &str, x: f64, y: f64, words: &str) -> Vec<Element> {
    let mut frame = Element::new(id.into(), Kind::Rectangle, rect(x, y));
    let text = Text {
        container: Some(id.into()),
        ..Text::new(words)
    };
    let tid = format!("{id}t");
    let mut value = frame.to_value();
    value["boundElements"] = json!([{"id": tid, "type": "text"}]);
    frame = Element::from_value(value).unwrap();
    let text = Element::new(tid.as_str().into(), Kind::Text(text), rect(x, y));
    vec![frame, text]
}

fn free(id: &str, y: f64, words: &str) -> Element {
    Element::new(id.into(), Kind::Text(Text::new(words)), rect(0.0, y))
}

fn arrow(id: &str, from: &str, to: &str, start: Head, end: Head) -> Element {
    let mut line = Linear::line(vec![[0.0, 0.0], [10.0, 10.0]]);
    line.start = Some(eco_canvas::Binding::new(from.into(), 0.0, 1.0));
    line.end = Some(eco_canvas::Binding::new(to.into(), 0.0, 1.0));
    line.start_head = start;
    line.end_head = end;
    Element::new(id.into(), Kind::Arrow(line), rect(0.0, 0.0))
}

fn scene(elements: Vec<Element>) -> Scene {
    let mut editor = Editor::new(Scene::new(), 1);
    editor.apply(Command::Add(elements)).unwrap();
    editor.into_scene()
}

fn all(scene: &Scene) -> Vec<ElementId> {
    scene.elements().iter().map(|e| e.id.clone()).collect()
}

fn titles(pieces: &[Piece]) -> Vec<&str> {
    pieces.iter().map(|p| p.title.as_str()).collect()
}

#[test]
fn shapes_and_texts_with_words_and_nothing_else() {
    let mut elements = boxed("b", 0.0, 100.0, "**Segunda**\ndetalle\nmás");
    elements.extend(boxed("a", 0.0, 0.0, "Primera"));
    elements.extend(boxed("e", 0.0, 50.0, "  "));
    elements.push(Element::new("v".into(), Kind::Ellipse, rect(0.0, 0.0)));
    elements.push(arrow("x", "a", "b", Head::None, Head::Arrow));
    let mut card = boxed("c", 0.0, 500.0, "Tarjeta");
    let mut value = card[0].to_value();
    value["link"] = json!("quetzal://note/a.md");
    value["customData"] = json!({"quetzal": {"card": 1}});
    card[0] = Element::from_value(value).unwrap();
    elements.extend(card);
    let scene = scene(elements);
    let found = pieces(&scene, &all(&scene));
    assert_eq!(titles(&found), ["Primera", "Segunda"]);
    assert_eq!(found[1].body, "detalle\nmás");
    assert_eq!(found[1].element, "b".into());
    // The bound text alone stands for its shape.
    assert_eq!(titles(&pieces(&scene, &["at".into()])), ["Primera"]);
    assert!(pieces(&scene, &["x".into(), "v".into()]).is_empty());
}

#[test]
fn a_free_text_gives_one_task_per_list_item_only_when_all_are_items() {
    let listed = scene(vec![free(
        "l",
        0.0,
        "- Uno\n\n* Dos\n3. Tres\n[ ] Cuatro\n- [x] Cinco",
    )]);
    let found = pieces(&listed, &all(&listed));
    assert_eq!(titles(&found), ["Uno", "Dos", "Tres", "Cuatro", "Cinco"]);
    assert_eq!(
        found.iter().map(|p| p.done).collect::<Vec<_>>(),
        [false, false, false, false, true]
    );
    assert!(found.iter().all(|p| p.listed));
    let prose = scene(vec![free("p", 0.0, "Plan\n- Uno\n- Dos")]);
    let found = pieces(&prose, &all(&prose));
    assert_eq!(titles(&found), ["Plan"]);
    assert_eq!(found[0].body, "- Uno\n- Dos");
    assert!(!found[0].listed);
    let one = scene(vec![free("o", 0.0, "- Sola")]);
    assert_eq!(titles(&pieces(&one, &all(&one))), ["Sola"]);
    assert!(list_item("*negrita*").is_none() && list_item("2026 fue").is_none());
}

#[test]
fn arrows_say_who_waits_for_whom() {
    let mut elements = boxed("a", 0.0, 0.0, "A");
    elements.extend(boxed("b", 0.0, 100.0, "B"));
    elements.extend(boxed("c", 0.0, 200.0, "C"));
    elements.push(arrow("1", "a", "b", Head::None, Head::Arrow));
    // Again, and through the bound text: still one.
    elements.push(arrow("2", "at", "b", Head::None, Head::Arrow));
    // Pointing back: b waits for c.
    elements.push(arrow("3", "b", "c", Head::Arrow, Head::None));
    // Both ways, or onto itself: nothing.
    elements.push(arrow("4", "a", "c", Head::Arrow, Head::Arrow));
    elements.push(arrow("5", "a", "a", Head::None, Head::Arrow));
    let found = arrows(&scene(elements));
    assert_eq!(found, [("a".into(), "b".into()), ("c".into(), "b".into())]);
}

#[test]
fn loops_are_found_and_the_rest_is_not() {
    assert_eq!(
        in_cycle(&[(0, 1), (1, 2), (2, 0), (2, 3)]),
        [true, true, true, false]
    );
    assert_eq!(in_cycle(&[(0, 1), (1, 0)]), [true, true]);
    assert_eq!(in_cycle(&[(0, 1), (0, 2), (1, 2)]), [false, false, false]);
}
