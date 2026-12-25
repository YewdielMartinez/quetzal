//! Smart guides and the grid while moving and resizing.

use eco_canvas::{Command, Element, ElementId, Kind, Rect};
use gpui::{Modifiers, TestAppContext};

use super::{assert_rect, board};
use crate::canvas::actions::Action;

fn ctrl() -> Modifiers {
    Modifiers {
        control: true,
        ..Modifiers::default()
    }
}

#[gpui::test]
fn guides_correct_a_move_and_ctrl_lets_go(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let none = Modifiers::default();
    rig.draw("r", [-200.0, -100.0], [-120.0, -40.0]);
    let b = rig.draw("r", [0.0, 20.0], [80.0, 80.0]);
    // Three units short of the top of the other.
    rig.down([0.0, 35.0], none);
    rig.to([0.0, -82.0], none);
    assert_rect(rig.rect(&b), [0.0, -100.0, 80.0, 60.0]);
    assert!(rig.view(|v| !v.ui.snap.guides.is_empty()));
    // Held during the same drag, it lets go; released, it snaps again.
    rig.to([0.0, -82.0], ctrl());
    assert_rect(rig.rect(&b), [0.0, -97.0, 80.0, 60.0]);
    assert!(rig.view(|v| v.ui.snap.guides.is_empty()));
    rig.to([0.0, -82.0], none);
    rig.up([0.0, -82.0], none);
    assert_rect(rig.rect(&b), [0.0, -100.0, 80.0, 60.0]);
    assert!(
        rig.view(|v| v.ui.snap.guides.is_empty()),
        "gone with the drag"
    );
    rig.keys("ctrl-z");
    assert_rect(rig.rect(&b), [0.0, 20.0, 80.0, 60.0]);

    // Turned off, nothing pulls.
    rig.with_view(|view, window, cx| view.run_action(Action::Guides, window, cx));
    rig.drag([0.0, 35.0], [0.0, -82.0], none);
    assert_rect(rig.rect(&b), [0.0, -97.0, 80.0, 60.0]);
}

#[gpui::test]
fn resizing_snaps_and_so_does_the_grid(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let none = Modifiers::default();
    rig.draw("r", [200.0, 100.0], [260.0, 140.0]);
    let b = rig.draw("r", [0.0, 20.0], [80.0, 80.0]);
    // The right side, to three units short of the other's left one.
    rig.drag([84.0, 50.0], [201.0, 50.0], none);
    assert_rect(rig.rect(&b), [0.0, 20.0, 200.0, 60.0]);
    rig.keys("ctrl-z");
    rig.drag([84.0, 50.0], [201.0, 50.0], ctrl());
    assert_rect(rig.rect(&b), [0.0, 20.0, 197.0, 60.0]);

    rig.keys("ctrl-z ctrl-'");
    rig.drag([0.0, 35.0], [13.0, 43.0], none);
    assert_rect(rig.rect(&b), [20.0, 20.0, 80.0, 60.0]);
    rig.keys("ctrl-z");
    rig.drag([84.0, 50.0], [97.0, 50.0], none);
    assert_rect(rig.rect(&b), [0.0, 20.0, 100.0, 60.0]);
}

#[gpui::test]
fn a_move_applied_only_on_release_snaps_too(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let none = Modifiers::default();
    let boxed = |id: String, x: f64, y: f64, w: f64, h: f64| {
        Element::new(id.as_str().into(), Kind::Rectangle, Rect { x, y, w, h })
    };
    let mut all = vec![boxed("target".into(), -200.0, -100.0, 80.0, 60.0)];
    all.push(boxed("held".into(), 0.0, 20.0, 80.0, 60.0));
    all.extend((0..520).map(|i| boxed(format!("n{i}"), 10.0, 30.0, 4.0, 4.0)));
    let ids: Vec<ElementId> = all[1..].iter().map(|e| e.id.clone()).collect();
    rig.with_view(|view, _, cx| {
        view.apply(Command::Add(all), cx).unwrap();
        view.set_selection(ids, cx);
    });
    rig.down([0.0, 35.0], none);
    rig.to([0.0, -82.0], none);
    let pending = rig.view(|v| v.ui.pending.as_ref().map(|p| p.by));
    assert_eq!(pending, Some([0.0, -120.0]));
    rig.up([0.0, -82.0], none);
    assert_rect(rig.rect(&"held".into()), [0.0, -100.0, 80.0, 60.0]);
}
