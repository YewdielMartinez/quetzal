//! The pen, held keys, the toolbar and very large drags.

use eco_canvas::{Element, ElementId, Kind};
use gpui::{Modifiers, TestAppContext};

use super::{board, close, BOARD};
use crate::canvas::tool::Tool;

#[gpui::test]
fn limpio_or_a_mano_applies_to_the_selection_and_is_remembered(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    std::fs::create_dir_all(rig.dir.path().join("data")).unwrap();
    let id = rig.draw("r", [-100.0, -50.0], [20.0, 30.0]);
    rig.click_on("stroke-hand", 1);
    assert_eq!(rig.one(&id).style.roughness, 1.0);
    rig.keys("ctrl-z");
    assert_eq!(rig.one(&id).style.roughness, 0.0);
    let drawn = rig.draw("o", [50.0, 50.0], [120.0, 120.0]);
    assert_eq!(rig.one(&drawn).style.roughness, 1.0);
    rig.rest();
    rig.rest();
    let settings = std::fs::read_to_string(rig.dir.path().join("data/settings.json")).unwrap();
    assert!(
        settings.contains("\"canvas_stroke\": \"hand\""),
        "{settings}"
    );
}

#[gpui::test]
fn holding_an_arrow_key_is_one_step_that_ends_on_release(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let id = rig.draw("r", [-100.0, -50.0], [20.0, 30.0]);
    rig.rest();
    rig.keys("right right right");
    rig.cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("right").unwrap(),
    });
    rig.rest();
    assert!(rig.read(BOARD).contains("-97"));
    rig.keys("ctrl-z");
    assert_eq!(rig.one(&id).rect.x, -100.0);
}

#[gpui::test]
fn a_toolbar_button_leaves_the_keys_with_the_board(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    rig.double_click([0.0, 0.0]);
    rig.cx.simulate_input("x");
    rig.click_on("tool-rectangle", 1);
    rig.keys("o");
    assert_eq!(rig.view(|v| v.tool()), Tool::Ellipse);
    assert_eq!(rig.elements().len(), 1);
}

#[gpui::test]
fn a_very_large_drag_is_applied_on_release_as_one_step(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let none = Modifiers::default();
    let many = (0..600)
        .map(|i| {
            let rect = eco_canvas::Rect {
                x: f64::from(i % 30) * 10.0 - 150.0,
                y: f64::from(i / 30) * 10.0 - 100.0,
                w: 6.0,
                h: 6.0,
            };
            Element::new(format!("m{i}").into(), Kind::Rectangle, rect)
        })
        .collect();
    rig.app.update(rig.cx, |app, cx| {
        app.canvas.view.update(cx, |view, cx| {
            view.apply(eco_canvas::Command::Add(many), cx).unwrap();
        });
    });
    rig.cx.run_until_parked();
    rig.keys("ctrl-a");
    let first: ElementId = "m0".into();
    rig.down([0.0, 0.0], none);
    rig.to([50.0, 0.0], none);
    assert_eq!(rig.one(&first).rect.x, -150.0, "only painted moved");
    rig.keys("escape");
    rig.up([50.0, 0.0], none);
    assert_eq!(rig.one(&first).rect.x, -150.0);
    rig.keys("ctrl-a");
    rig.drag([0.0, 0.0], [50.0, 0.0], none);
    assert!(close(rig.one(&first).rect.x, -100.0));
    rig.keys("ctrl-z");
    assert_eq!(rig.one(&first).rect.x, -150.0);
    assert_eq!(rig.elements().len(), 600);
}
