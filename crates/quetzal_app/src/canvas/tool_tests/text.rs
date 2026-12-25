//! Writing on the board, and what must not lose it: leaving, closing, reloading, shortcuts.

use eco_canvas::{Element, Kind, Scene, Text};
use gpui::{Modifiers, TestAppContext};

use super::{board, BOARD};
use crate::canvas::tool::Tool;
use crate::tasks::window_tests::{open, Rig};

fn words(e: &Element) -> &Text {
    match &e.kind {
        Kind::Text(t) => t,
        _ => panic!("not a text"),
    }
}

impl Rig<'_> {
    fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    fn writing(&mut self) -> bool {
        self.view(|v| v.writing.is_some())
    }
}

const LONG: &str = "Acción rápida: una frase con ñandú y pingüino que no cabe en la figura";

#[gpui::test]
fn text_in_a_shape_wraps_grows_it_and_is_one_step(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let id = rig.draw("r", [-80.0, -30.0], [80.0, 30.0]);
    let before = rig.json();
    rig.keys("enter");
    assert!(rig.writing());
    rig.type_text(LONG);
    let shape = rig.one(&id);
    let text = rig.elements()[1].clone();
    let t = words(&text);
    assert_eq!(t.original, LONG);
    assert!(t.text.contains('\n'));
    assert_eq!(t.container.as_ref(), Some(&id));
    assert_eq!(t.font_family, 2);
    assert!(shape.rect.h > 60.0 && text.rect.h <= shape.rect.h);
    assert!(text.rect.w <= shape.rect.w);
    rig.keys("escape");
    assert!(!rig.writing());
    assert_eq!(rig.selected(), std::slice::from_ref(&id));
    rig.keys("ctrl-z");
    assert_eq!(rig.elements().len(), 1);
    assert_eq!(rig.one(&id).rect.h, 60.0);
    assert_ne!(rig.json(), before, "versions grow");
    rig.keys("ctrl-y");
    assert_eq!(rig.elements().len(), 2);

    // Again in the same shape: Enter adds a line, and deleting everything removes the text.
    rig.keys("enter enter");
    rig.type_text("fin");
    assert!(words(&rig.elements()[1]).original.ends_with("figura\nfin"));
    rig.keys("ctrl-a backspace escape");
    assert_eq!(rig.elements().len(), 1);
    rig.keys("ctrl-z");
    assert_eq!(rig.elements().len(), 2);
}

#[gpui::test]
fn double_click_writes_free_text_and_empty_text_leaves_nothing(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let none = Modifiers::default();
    rig.double_click([0.0, 0.0]);
    assert!(rig.writing());
    rig.type_text("  ");
    rig.keys("escape");
    assert!(rig.elements().is_empty() && !rig.writing());
    assert!(rig.view(|v| !v.can_undo()));

    rig.double_click([0.0, 0.0]);
    rig.type_text("Hola");
    // A click outside ends it, and only that.
    rig.click([200.0, 100.0], none);
    assert!(!rig.writing());
    let text = rig.elements()[0].clone();
    assert_eq!(words(&text).text, "Hola");
    assert_eq!((text.rect.x, words(&text).container.clone()), (0.0, None));
    assert!(text.rect.w > 10.0 && text.rect.h == 25.0);

    // The text tool: in a shape if clicked inside one.
    let shape = rig.draw("d", [-200.0, 50.0], [-40.0, 150.0]);
    rig.keys("t");
    rig.click([-120.0, 100.0], none);
    rig.type_text("Sí");
    rig.keys("escape");
    assert_eq!(words(&rig.elements()[2]).container, Some(shape));
    assert_eq!(rig.view(|v| v.tool()), Tool::Select);
}

#[gpui::test]
fn no_shortcut_acts_while_typing_or_under_a_dialog(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let id = rig.draw("r", [-80.0, -30.0], [80.0, 30.0]);
    rig.keys("enter");
    rig.keys("r v e 1 space delete backspace left ctrl-a ctrl-z ctrl-y q");
    assert!(rig.writing());
    assert_eq!(rig.view(|v| v.tool()), Tool::Select);
    assert!(rig.elements().iter().any(|e| e.id == id));
    rig.keys("escape");
    let count = rig.elements().len();

    // A dialog with a field, and one without.
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.ask_new_canvas(window, cx);
    });
    rig.cx.run_until_parked();
    rig.keys("r delete ctrl-a");
    assert_eq!(rig.elements().len(), count);
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.close_dialog(window, cx);
        app.focus_editor(window, cx);
    });
    rig.cx.run_until_parked();
    let path = rig.vault.join(BOARD);
    rig.app.update(rig.cx, |app, cx| {
        app.ask_delete_canvas(path.clone(), cx);
    });
    rig.cx.run_until_parked();
    rig.keys("r delete");
    assert_eq!(rig.elements().len(), count);
    assert_eq!(rig.view(|v| v.tool()), Tool::Select);
}

#[gpui::test]
fn what_is_typed_survives_leaving_switching_and_closing(cx: &mut TestAppContext) {
    let other = "Pizarras/b.excalidraw";
    let mut rig = open(
        cx,
        &[
            (BOARD, Scene::new().to_json()),
            (other, Scene::new().to_json()),
        ],
    );
    rig.show(BOARD);
    rig.double_click([0.0, 0.0]);
    rig.type_text("uno");
    // To another board without ending the text.
    rig.show(other);
    assert!(rig.read(BOARD).contains("\"uno\""));
    assert!(!rig.writing());

    rig.double_click([0.0, 0.0]);
    rig.type_text("dos");
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.go_to(crate::app::Nav::Notes, window, cx);
    });
    rig.cx.run_until_parked();
    assert!(rig.read(other).contains("\"dos\""));

    rig.show(BOARD);
    rig.double_click([0.0, 100.0]);
    rig.type_text("tres");
    // Closing the window.
    assert!(rig.app.update(rig.cx, |app, cx| app.flush_all(cx)));
    assert!(rig.read(BOARD).contains("\"tres\""));

    // The autosave does not wait for the end either.
    rig.double_click([0.0, 200.0]);
    rig.type_text("cuatro");
    rig.rest();
    assert!(rig.read(BOARD).contains("\"cuatro\""));
    // Undo from the toolbar ends the text first: it can be redone.
    rig.click_on("canvas-undo", 1);
    assert!(!rig.writing());
    rig.click_on("canvas-redo", 1);
    assert!(rig.json().contains("\"cuatro\""));
}

/// An agent writing the file, seen by the watcher or by `check_disk`.
fn external_write(rig: &mut Rig) {
    let file = rig.vault.join(BOARD);
    let text = std::fs::read_to_string(&file).unwrap();
    let theirs = text.replace("\"#ffffff\"", "\"#fffffe\"");
    assert_ne!(text, theirs);
    std::fs::write(&file, theirs).unwrap();
    rig.app.update(rig.cx, |app, cx| {
        app.canvas.view.update(cx, |view, cx| view.check_disk(cx));
    });
    for _ in 0..20 {
        rig.cx.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[gpui::test]
fn a_reload_waits_for_the_gesture_and_for_the_text(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let none = Modifiers::default();
    rig.draw("r", [-100.0, -50.0], [20.0, 30.0]);
    rig.keys("escape");
    rig.rest();

    // In the middle of a marquee nothing is replaced; once released, the new file shows.
    rig.down([-200.0, -150.0], none);
    rig.to([200.0, 150.0], none);
    external_write(&mut rig);
    assert!(rig.json().contains("\"#ffffff\""));
    assert_eq!(rig.selected().len(), 1);
    rig.up([200.0, 150.0], none);
    for _ in 0..100 {
        rig.cx.run_until_parked();
        if rig.json().contains("\"#fffffe\"") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(rig.json().contains("\"#fffffe\""));
    assert_eq!(rig.selected().len(), 1, "what still exists stays selected");

    // While typing the same: the field stays, and the next change asks which to keep.
    let file = rig.vault.join(BOARD);
    let white = std::fs::read_to_string(&file)
        .unwrap()
        .replace("#fffffe", "#ffffff");
    std::fs::write(&file, white).unwrap();
    rig.show(BOARD);
    rig.keys("ctrl-a delete");
    rig.double_click([0.0, 100.0]);
    rig.type_text("mío");
    rig.rest();
    external_write(&mut rig);
    assert!(rig.writing());
    assert!(rig.json().contains("\"mío\""));
    rig.type_text(" y más");
    rig.rest();
    assert!(rig.view(|v| v.in_conflict()));
    assert!(rig.writing() && rig.json().contains("mío y más"));
}

#[gpui::test]
fn zooming_while_writing_keeps_the_field_and_the_text(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    rig.double_click([0.0, 0.0]);
    rig.type_text("antes");
    rig.app.update(rig.cx, |app, cx| {
        app.canvas.view.update(cx, |view, cx| view.zoom_to(2.5, cx));
    });
    rig.cx.run_until_parked();
    assert!(rig.writing());
    rig.type_text(" y después");
    assert_eq!(words(&rig.elements()[0]).text, "antes y después");
    // A file changed meanwhile is read once the text ends, if nothing was typed.
    rig.keys("escape");
    rig.rest();
    rig.keys("enter");
    external_write(&mut rig);
    assert!(rig.json().contains("\"#ffffff\""));
    rig.keys("escape");
    for _ in 0..100 {
        rig.cx.run_until_parked();
        if rig.json().contains("\"#fffffe\"") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(rig.json().contains("\"#fffffe\""));
}
