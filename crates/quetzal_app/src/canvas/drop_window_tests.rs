//! Files dragged from the tree to the board, in the real window, on temporary folders.

use eco_canvas::{Element, Kind, Point, Scene};
use gpui::{Modifiers, MouseButton, Pixels, TestAppContext};
use quetzal_vault::{Root, RootKind};

use super::image_tests::png;
use super::tool_tests::BOARD;
use crate::tasks::window_tests::{open, until, Rig};

const OTHER: &str = "b.excalidraw";

fn rig(cx: &mut TestAppContext) -> Rig<'_> {
    let empty = Scene::new().to_json();
    let mut rig = open(
        cx,
        &[
            (BOARD, empty.clone()),
            (OTHER, empty),
            ("Nota.md", "hola".to_string()),
            ("datos.pdf", "%PDF".to_string()),
        ],
    );
    std::fs::write(rig.vault.join("foto.png"), png(20, 20, 9)).unwrap();
    rig.show(BOARD);
    until(&rig.app, rig.cx, |app| {
        ["Nota", "datos", "foto", "b"]
            .iter()
            .all(|name| app.rows.iter().any(|r| r.label.starts_with(name)))
    });
    until(&rig.app, rig.cx, |app| !app.board_index.is_empty());
    rig
}

impl Rig<'_> {
    /// The middle of the row of the tree whose name starts with `name`.
    fn row(&mut self, name: &str) -> gpui::Point<Pixels> {
        self.cx.run_until_parked();
        let label = self.app.read_with(self.cx, |app, _| {
            let found = app.rows.iter().find(|r| r.label.starts_with(name));
            found.expect("row").label.clone()
        });
        let selector: &'static str = format!("tree:{label}").leak();
        self.cx.debug_bounds(selector).expect(selector).center()
    }

    fn drag_row(&mut self, name: &str, to: Point) {
        let (from, to) = (self.row(name), self.at(to));
        let none = Modifiers::default();
        self.cx.simulate_mouse_down(from, MouseButton::Left, none);
        for at in [
            gpui::point(from.x + gpui::px(20.0), from.y),
            gpui::point(to.x - gpui::px(5.0), to.y),
            to,
        ] {
            self.cx
                .simulate_mouse_move(at, Some(MouseButton::Left), none);
        }
        self.cx.simulate_mouse_up(to, MouseButton::Left, none);
        self.cx.run_until_parked();
    }

    fn frames(&mut self) -> Vec<Element> {
        let mut all = self.elements();
        all.retain(|e| !matches!(e.kind, Kind::Text(_)));
        all
    }

    fn told(&mut self) -> Option<String> {
        self.app.read_with(self.cx, |app, _| app.notice.clone())
    }
}

#[gpui::test]
fn a_note_and_a_board_become_cards_where_they_are_dropped(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.drag_row("Nota", [-100.0, -60.0]);
    let frames = rig.frames();
    assert_eq!(frames.len(), 1);
    let card = &frames[0];
    assert!(super::link::is_card(card), "{:?}", card.link);
    let centre = card.center();
    assert!((centre[0] + 100.0).abs() < 2.0 && (centre[1] + 60.0).abs() < 2.0);
    assert_eq!(rig.selected(), std::slice::from_ref(&card.id));

    rig.drag_row("b", [100.0, 80.0]);
    let frames = rig.frames();
    assert_eq!(frames.len(), 2);
    assert!(frames[1].link.as_deref().unwrap().contains("b.excalidraw"));
    assert_eq!(rig.selected(), std::slice::from_ref(&frames[1].id));
    // One drop is one step.
    rig.keys("ctrl-z");
    assert_eq!(rig.frames().len(), 1);
    rig.keys("ctrl-z");
    assert!(rig.elements().is_empty());
}

#[gpui::test]
fn a_picture_is_inserted_and_other_files_are_refused(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    rig.drag_row("datos", [0.0, 0.0]);
    assert!(rig.elements().is_empty());
    rig.drag_row("foto", [50.0, 40.0]);
    until(&rig.app, rig.cx, |app| app.canvas.open);
    for _ in 0..500 {
        rig.cx.run_until_parked();
        if !rig.elements().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let elements = rig.elements();
    assert_eq!(elements.len(), 1);
    assert!(matches!(elements[0].kind, Kind::Image(_)));
    assert_eq!(rig.selected(), std::slice::from_ref(&elements[0].id));
    rig.keys("ctrl-z");
    assert!(rig.elements().is_empty());
}

#[gpui::test]
fn a_board_is_not_dropped_on_itself_and_a_conflict_stops_it(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    // The open board lies in a folder of the tree.
    let own = rig.vault.join(OTHER);
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.open_canvas(own.clone(), window, cx);
    });
    until(&rig.app, rig.cx, |app| app.canvas.editing);
    for _ in 0..500 {
        rig.cx.run_until_parked();
        if rig.view(|v| v.editor().is_some()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    rig.drag_row("b", [0.0, 0.0]);
    assert!(rig.elements().is_empty());

    rig.app.update(rig.cx, |app, cx| {
        app.canvas.view.update(cx, |view, _| view.conflict = true);
    });
    rig.drag_row("Nota", [0.0, 0.0]);
    assert!(rig.elements().is_empty());
    assert!(rig.told().is_some_and(|n| n.contains("cambió en disco")));
}

#[gpui::test]
fn a_read_only_board_is_not_changed(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    let folder = rig.dir.path().join("fija");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("Plan.excalidraw");
    std::fs::write(&file, Scene::new().to_json()).unwrap();
    rig.app.update(rig.cx, |app, _| {
        let root = Root::new(&folder, RootKind::Manual).read_only();
        drop(app.service.as_ref().unwrap().mount(vec![root]));
    });
    until(&rig.app, rig.cx, |app| {
        let vault = app.service.as_ref().unwrap().read();
        vault.root_of(&file).is_some()
    });
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.open_canvas(file.clone(), window, cx);
    });
    for _ in 0..500 {
        rig.cx.run_until_parked();
        if rig.view(|v| v.editor().is_some()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    rig.drag_row("Nota", [0.0, 0.0]);
    assert!(rig.elements().is_empty());
    assert!(rig.told().is_some_and(|n| n.contains("solo lectura")));
}

#[gpui::test]
fn a_plain_click_on_a_file_still_opens_it(cx: &mut TestAppContext) {
    let mut rig = rig(cx);
    let at = rig.row("Nota");
    rig.cx.simulate_click(at, Modifiers::default());
    until(&rig.app, rig.cx, |app| {
        app.tabs.active().is_some_and(|t| t.title == "Nota")
    });
}
