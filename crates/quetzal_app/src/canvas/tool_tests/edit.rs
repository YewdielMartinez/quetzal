//! Layers, groups, locks, the clipboard, the context menu and text while it is edited.

use eco_canvas::{Element, ElementId, Kind, TextAlign};
use gpui::{ClipboardItem, Modifiers, MouseButton, TestAppContext};

use super::{assert_rect, board};
use crate::canvas::props::Choice;
use crate::canvas::select;
use crate::canvas::tool::Tool;
use crate::tasks::window_tests::Rig;

impl Rig<'_> {
    fn right_click(&mut self, p: [f64; 2]) {
        let at = self.at(p);
        let none = Modifiers::default();
        self.cx.simulate_mouse_down(at, MouseButton::Right, none);
        self.cx.simulate_mouse_up(at, MouseButton::Right, none);
        self.cx.run_until_parked();
    }

    fn menu(&mut self) -> Vec<&'static str> {
        self.view(|v| {
            v.menu_entries()
                .into_iter()
                .flatten()
                .map(|e| e.0)
                .collect()
        })
    }

    fn clip(&mut self) -> String {
        self.cx
            .read_from_clipboard()
            .and_then(|c| c.text())
            .unwrap_or_default()
    }

    fn put_clip(&mut self, text: &str) {
        self.cx
            .write_to_clipboard(ClipboardItem::new_string(text.into()));
    }

    fn order(&mut self) -> Vec<ElementId> {
        self.elements().into_iter().map(|e| e.id).collect()
    }

    fn notice(&mut self) -> Option<String> {
        self.app.read_with(self.cx, |app, _| app.notice.clone())
    }

    fn two_boxes(&mut self) -> (ElementId, ElementId) {
        let a = self.draw("r", [-200.0, -100.0], [-120.0, -40.0]);
        let b = self.draw("r", [0.0, 20.0], [80.0, 80.0]);
        (a, b)
    }
}

#[gpui::test]
fn groups_layers_duplicates_and_flips_by_keyboard(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let (a, b) = rig.two_boxes();
    rig.keys("ctrl-a ctrl-g");
    assert!(!rig.app.read_with(rig.cx, |app, _| app.graph_open));
    assert_eq!(rig.one(&a).groups, rig.one(&b).groups);
    assert_eq!(rig.one(&a).groups.len(), 1);
    rig.keys("ctrl-shift-g");
    assert!(rig.one(&a).groups.is_empty());

    rig.select(&[&a]);
    rig.keys("ctrl-shift-up");
    assert_eq!(rig.order(), [b.clone(), a.clone()]);
    rig.keys("ctrl-down");
    assert_eq!(rig.order(), [a.clone(), b.clone()]);
    rig.keys("ctrl-}");
    assert_eq!(rig.order(), [b.clone(), a.clone()]);
    rig.keys("ctrl-{");
    assert_eq!(rig.order(), [a.clone(), b.clone()]);

    rig.keys("ctrl-d");
    assert_eq!(rig.elements().len(), 3);
    let copy = rig.selected()[0].clone();
    assert!(copy != a);
    assert_rect(rig.rect(&copy), [-190.0, -90.0, 80.0, 60.0]);

    let line = rig.draw("l", [100.0, -100.0], [160.0, -60.0]);
    rig.keys("shift-h");
    assert_rect(rig.rect(&line), [100.0, -100.0, 60.0, 40.0]);
    assert_eq!(rig.one(&line).kind.points().unwrap()[1][0], -60.0);
    rig.keys("shift-v");
    assert_eq!(rig.one(&line).kind.points().unwrap()[1][1], -40.0);
    assert_eq!(
        rig.view(|v| v.tool()),
        Tool::Select,
        "not the letter's tool"
    );
}

#[gpui::test]
fn ctrl_g_is_the_graph_everywhere_else(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let id = rig.draw("r", [0.0, 0.0], [160.0, 80.0]);
    // Typing on the board: the key is not the board's.
    rig.keys("enter");
    rig.keys("ctrl-g");
    assert!(rig.app.read_with(rig.cx, |app, _| app.graph_open));
    rig.keys("ctrl-g");
    assert!(!rig.app.read_with(rig.cx, |app, _| app.graph_open));
    assert!(rig.one(&id).groups.is_empty());
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.go_to(crate::app::Nav::Notes, window, cx);
    });
    rig.cx.run_until_parked();
    rig.keys("ctrl-g");
    assert!(rig.app.read_with(rig.cx, |app, _| app.graph_open));
}

#[gpui::test]
fn a_locked_element_stays_until_it_is_unlocked(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let (a, b) = rig.two_boxes();
    rig.select(&[&a]);
    rig.keys("ctrl-shift-l");
    assert!(rig.one(&a).locked);
    assert!(rig.view(|v| v.properties()).unwrap().locked);
    rig.keys("escape");
    let before = rig.rect(&a);
    // Neither a drag from its outline nor a marquee takes it.
    rig.drag([-200.0, -70.0], [-160.0, -20.0], Modifiers::default());
    assert_rect(rig.rect(&a), before);
    assert!(!rig.selected().contains(&a));
    rig.drag([-260.0, -160.0], [140.0, 140.0], Modifiers::default());
    assert_eq!(rig.selected(), std::slice::from_ref(&b));
    rig.right_click([-200.0, -70.0]);
    assert_eq!(rig.selected(), std::slice::from_ref(&a));
    assert_eq!(rig.menu(), ["lock", "copy"]);
    rig.click_on("canvas-menu-menu-lock", 1);
    assert!(!rig.one(&a).locked);
}

#[gpui::test]
fn the_menu_depends_on_where_it_is_asked(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let (a, _) = rig.two_boxes();
    rig.right_click([-200.0, -70.0]);
    assert_eq!(rig.selected(), std::slice::from_ref(&a));
    let menu = rig.menu();
    for wanted in [
        "cut",
        "copy",
        "duplicate",
        "front",
        "back",
        "lock",
        "delete",
    ] {
        assert!(menu.contains(&wanted), "{wanted}");
    }
    assert!(!menu.contains(&"group") && !menu.contains(&"grid"));
    assert!(rig.view(|v| v.menu.is_open()));
    rig.click_on("canvas-menu-menu-duplicate", 1);
    assert_eq!(rig.elements().len(), 3);
    rig.right_click([250.0, 150.0]);
    assert_eq!(
        rig.menu(),
        [
            "paste",
            "insert-image",
            "export",
            "copy-image",
            "select-all",
            "fit",
            "grid",
            "guides"
        ]
    );
    rig.click_on("canvas-menu-menu-grid", 1);
    assert!(rig.view(|v| v.prefs().grid));
    assert!(rig.app.read_with(rig.cx, |app, _| app.settings.canvas.grid));
    rig.keys("ctrl-'");
    assert!(!rig.view(|v| v.prefs().grid));
}

#[gpui::test]
fn copy_cut_and_paste_go_through_the_clipboard(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let id = rig.draw("r", [-80.0, -40.0], [80.0, 40.0]);
    rig.keys("enter");
    rig.cx.simulate_input("Hola");
    rig.keys("escape");
    rig.select(&[&id]);
    rig.keys("ctrl-c");
    assert!(rig.clip().contains("excalidraw/clipboard"));
    rig.hover([200.0, 150.0]);
    rig.keys("ctrl-v");
    assert_eq!(rig.elements().len(), 4);
    let pasted = rig.selected()[0].clone();
    let centre = rig.one(&pasted).center();
    assert!((centre[0] - 200.0).abs() < 1.0 && (centre[1] - 150.0).abs() < 1.0);
    let inside = rig.one(&pasted).bound[0].id.clone();
    assert!(
        matches!(&rig.one(&inside).kind, Kind::Text(t) if t.container.as_ref() == Some(&pasted))
    );
    rig.keys("ctrl-z");
    assert_eq!(rig.elements().len(), 2);

    rig.select(&[&id]);
    rig.keys("ctrl-x");
    assert!(rig.elements().is_empty());
    rig.keys("ctrl-v");
    assert_eq!(rig.elements().len(), 2);

    // From the menu it lands where the menu was asked for; by key, at the pointer.
    rig.right_click([250.0, 150.0]);
    rig.click_on("canvas-menu-menu-paste", 1);
    let chosen = rig.selected()[0].clone();
    let centre = rig.one(&chosen).center();
    assert!((centre[0] - 250.0).abs() < 1.0 && (centre[1] - 150.0).abs() < 1.0);
    rig.hover([-200.0, -120.0]);
    rig.keys("ctrl-v");
    let chosen = rig.selected()[0].clone();
    let centre = rig.one(&chosen).center();
    assert!((centre[0] + 200.0).abs() < 1.0 && (centre[1] + 120.0).abs() < 1.0);
}

#[gpui::test]
fn plain_text_becomes_a_wrapped_text_element(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let long = "palabra ".repeat(80);
    rig.put_clip(&format!("Primera línea\r\n{long}\n"));
    rig.hover([0.0, 0.0]);
    rig.keys("ctrl-v");
    let [text]: [Element; 1] = rig.elements().try_into().unwrap();
    let Kind::Text(t) = &text.kind else {
        panic!("text");
    };
    assert!(t.original.starts_with("Primera línea\npalabra"));
    assert!(!t.auto_resize && text.rect.w <= 600.0);
    assert!(t.text.lines().count() > 3);
    let c = text.center();
    assert!(c[0].abs() < 1.0 && c[1].abs() < 1.0);
    rig.keys("ctrl-z");
    assert!(rig.elements().is_empty());
}

#[gpui::test]
fn a_hostile_paste_is_refused_or_harmless(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let element = r#"{"type":"rectangle","x":0,"y":0,"width":1,"height":1}"#;
    let many = vec![element; 20_001].join(",");
    rig.put_clip(&format!(
        r#"{{"type":"excalidraw/clipboard","elements":[{many}]}}"#
    ));
    rig.keys("ctrl-v");
    assert!(rig.elements().is_empty());
    assert!(rig.notice().unwrap().contains("demasiado grande"));

    rig.put_clip(&"{\"a\":".repeat(200_000));
    rig.keys("ctrl-v");
    assert!(rig.elements().is_empty());
    assert!(rig.notice().unwrap().contains("demasiado largo"));

    rig.put_clip(
        r#"{"type":"excalidraw/clipboard","elements":[
            {"type":"rectangle","x":1e300,"y":0,"width":5,"height":5},
            {"type":"arrow","points":"nope"}, 7, null]}"#,
    );
    rig.keys("ctrl-v");
    // What cannot be placed is left out, and nonsense numbers are replaced.
    for e in rig.elements() {
        assert!(matches!(e.kind, Kind::Rectangle) && e.rect.x.abs() < 1e6);
    }
}

/// The field sits where the text is painted, and stays when the look changes.
#[gpui::test]
fn text_does_not_move_when_it_is_edited(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let shape = rig.draw("r", [-160.0, -60.0], [160.0, 60.0]);
    rig.keys("enter");
    rig.cx.simulate_input("uno\nbastante más largo");
    rig.keys("escape");
    for align in [TextAlign::Left, TextAlign::Center, TextAlign::Right] {
        rig.select(&[&shape]);
        rig.choose(Choice::Align(align));
        let text = rig.elements().pop().unwrap();
        let b = text.local_bounds();
        let (left, right) = (rig.at([b.x, b.y]), rig.at([b.x + b.w, b.y]));
        rig.select(&[&shape]);
        rig.with_view(|view, window, _| window.focus(&view.focus));
        rig.keys("enter");
        let field = rig.cx.debug_bounds("canvas-writing").unwrap();
        let near = |a: gpui::Pixels, b: gpui::Pixels| (a - b).abs() < gpui::px(1.5);
        assert!(near(field.top(), left.y), "{align:?}");
        match align {
            TextAlign::Left => assert!(near(field.left(), left.x), "{field:?} {left:?}"),
            TextAlign::Center => assert!(near(field.center().x, (left.x + right.x) / 2.0)),
            TextAlign::Right => assert!(near(field.right(), right.x), "{field:?} {right:?}"),
        }
        // Zooming keeps the same field, with its caret and history.
        let entity = rig.view(|v| v.writing_field());
        rig.with_view(|view, _, cx| view.zoom_to(2.0, cx));
        assert_eq!(rig.view(|v| v.writing_field()), entity);
        rig.with_view(|view, _, cx| view.zoom_to(1.0, cx));
        rig.keys("escape");
        let after = rig.elements().pop().unwrap();
        assert_eq!(after.rect, text.rect, "{align:?}");
    }
}

#[gpui::test]
fn turned_text_is_drawn_and_has_a_rotation_handle(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    rig.double_click([0.0, 0.0]);
    rig.cx.simulate_input("Girado");
    rig.keys("escape");
    let id = rig.selected()[0].clone();
    let handle = select::handles(
        &rig.view(|v| v.editor().unwrap().scene().clone()),
        std::slice::from_ref(&id),
        1.0,
    )
    .into_iter()
    .find(|h| h.0 == select::Handle::Rotate)
    .expect("rotation handle");
    let centre = rig.one(&id).center();
    let meshed = rig.view(|v| v.cache.meshed);
    rig.drag(
        handle.1,
        [centre[0] + 60.0, centre[1]],
        Modifiers::default(),
    );
    let turned = rig.one(&id);
    assert!(
        (turned.angle - std::f64::consts::FRAC_PI_2).abs() < 0.05,
        "{}",
        turned.angle
    );
    assert!(!crate::canvas::sketch::parts(&turned).is_empty());
    assert!(
        rig.view(|v| v.cache.meshed) > meshed,
        "painted from its outline"
    );
}
