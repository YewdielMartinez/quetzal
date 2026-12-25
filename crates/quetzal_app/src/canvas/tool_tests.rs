//! The tools in the real window: simulated pointer and keys on temporary folders.

use std::time::Duration;

use eco_canvas::{Element, ElementId, Kind, Point, Scene};
use gpui::{px, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, TestAppContext};

use super::tool::Tool;
use super::CanvasView;
use crate::tasks::window_tests::{open, until, Rig};

mod edit;
mod guides;
mod more;
mod panel;
mod text;

pub(super) const BOARD: &str = "Pizarras/a.excalidraw";

pub(super) fn board(cx: &mut TestAppContext) -> Rig<'_> {
    let mut rig = open(cx, &[(BOARD, Scene::new().to_json())]);
    rig.show(BOARD);
    rig
}

pub(super) fn shift() -> Modifiers {
    Modifiers {
        shift: true,
        ..Modifiers::default()
    }
}

pub(super) fn alt() -> Modifiers {
    Modifiers {
        alt: true,
        ..Modifiers::default()
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.0
}

impl Rig<'_> {
    pub(super) fn show(&mut self, rel: &str) {
        until(&self.app, self.cx, |app| app.service.is_some());
        let path = self.vault.join(rel);
        self.app.update_in(self.cx, |app, window, cx| {
            app.open_canvas(path, window, cx);
        });
        self.cx.run_until_parked();
    }

    pub(super) fn view<R>(&mut self, f: impl FnOnce(&CanvasView) -> R) -> R {
        self.app
            .read_with(self.cx, |app, cx| f(app.canvas.view.read(cx)))
    }

    /// Where a world point is in the window.
    pub(super) fn at(&mut self, p: Point) -> gpui::Point<Pixels> {
        let [x, y] = self.view(|v| v.to_window(p));
        gpui::point(px(x), px(y))
    }

    pub(super) fn down(&mut self, p: Point, mods: Modifiers) {
        let at = self.at(p);
        self.cx.simulate_mouse_down(at, MouseButton::Left, mods);
    }

    pub(super) fn to(&mut self, p: Point, mods: Modifiers) {
        let at = self.at(p);
        self.cx
            .simulate_mouse_move(at, Some(MouseButton::Left), mods);
    }

    pub(super) fn hover(&mut self, p: Point) {
        let at = self.at(p);
        self.cx.simulate_mouse_move(at, None, Modifiers::default());
    }

    pub(super) fn up(&mut self, p: Point, mods: Modifiers) {
        let at = self.at(p);
        self.cx.simulate_mouse_up(at, MouseButton::Left, mods);
    }

    pub(super) fn drag(&mut self, from: Point, to: Point, mods: Modifiers) {
        self.down(from, mods);
        self.to([(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0], mods);
        self.to(to, mods);
        self.up(to, mods);
    }

    pub(super) fn click(&mut self, p: Point, mods: Modifiers) {
        self.down(p, mods);
        self.up(p, mods);
    }

    pub(super) fn double_click(&mut self, p: Point) {
        self.click(p, Modifiers::default());
        let position = self.at(p);
        self.cx.simulate_event(MouseDownEvent {
            position,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 2,
            first_mouse: false,
        });
        self.cx.simulate_event(MouseUpEvent {
            position,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: 2,
        });
    }

    pub(super) fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    pub(super) fn elements(&mut self) -> Vec<Element> {
        self.view(|v| {
            v.editor().map_or_else(Vec::new, |e| {
                e.scene().elements().iter().map(|e| (**e).clone()).collect()
            })
        })
    }

    pub(super) fn one(&mut self, id: &ElementId) -> Element {
        self.elements()
            .into_iter()
            .find(|e| &e.id == id)
            .expect("element")
    }

    pub(super) fn selected(&mut self) -> Vec<ElementId> {
        self.view(|v| v.selection().to_vec())
    }

    pub(super) fn json(&mut self) -> String {
        self.view(|v| v.editor().map_or_else(String::new, |e| e.scene().to_json()))
    }

    /// Draws with the tool of `key` and returns the new element.
    pub(super) fn draw(&mut self, key: &str, from: Point, to: Point) -> ElementId {
        self.keys(key);
        self.drag(from, to, Modifiers::default());
        self.elements().last().expect("drawn").id.clone()
    }

    pub(super) fn rect(&mut self, id: &ElementId) -> [f64; 4] {
        let r = self.one(id).local_bounds();
        [r.x, r.y, r.w, r.h]
    }

    /// Lets the autosave pause pass and waits for the writer.
    pub(super) fn rest(&mut self) {
        self.cx.executor().advance_clock(Duration::from_secs(5));
        self.cx.run_until_parked();
    }

    pub(super) fn click_on(&mut self, selector: &'static str, clicks: usize) {
        let bounds = self.cx.debug_bounds(selector).expect(selector);
        let position = bounds.center();
        for click_count in 1..=clicks {
            self.cx.simulate_event(MouseDownEvent {
                position,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count,
                first_mouse: false,
            });
            self.cx.simulate_event(MouseUpEvent {
                position,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count,
            });
        }
        self.cx.run_until_parked();
    }
}

pub(super) fn assert_rect(actual: [f64; 4], wanted: [f64; 4]) {
    assert!(
        actual.iter().zip(wanted).all(|(a, b)| close(*a, b)),
        "{actual:?} != {wanted:?}"
    );
}

#[gpui::test]
fn each_shape_is_drawn_selected_and_is_one_undo_step(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    for (i, key) in ["r", "d", "o", "l", "a"].into_iter().enumerate() {
        let x = -200.0 + 90.0 * i as f64;
        let id = rig.draw(key, [x, -50.0], [x + 60.0, 30.0]);
        assert_eq!(rig.elements().len(), i + 1, "{key}");
        assert_eq!(rig.selected(), std::slice::from_ref(&id));
        assert_eq!(rig.view(|v| v.tool()), Tool::Select);
        assert_rect(rig.rect(&id), [x, -50.0, 60.0, 80.0]);
    }
    let kinds: Vec<Kind> = rig.elements().into_iter().map(|e| e.kind).collect();
    assert!(matches!(
        kinds.as_slice(),
        [
            Kind::Rectangle,
            Kind::Diamond,
            Kind::Ellipse,
            Kind::Line(_),
            Kind::Arrow(_)
        ]
    ));
    // Limpio from the start.
    assert!(rig.elements().iter().all(|e| e.style.roughness == 0.0));
    rig.keys("ctrl-z ctrl-z");
    assert_eq!(rig.elements().len(), 3);
    rig.keys("ctrl-y ctrl-shift-z");
    assert_eq!(rig.elements().len(), 5);
    // Shift makes it square.
    rig.keys("r");
    rig.drag([0.0, 100.0], [50.0, 120.0], shift());
    let id = rig.elements()[5].id.clone();
    assert_rect(rig.rect(&id), [0.0, 100.0, 50.0, 50.0]);
}

#[gpui::test]
fn moving_resizing_and_rotating(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let id = rig.draw("r", [-100.0, -50.0], [20.0, 30.0]);
    let none = Modifiers::default();

    // The inside of a selected transparent shape moves it.
    rig.drag([-40.0, -10.0], [-10.0, 10.0], none);
    assert_rect(rig.rect(&id), [-70.0, -30.0, 120.0, 80.0]);
    rig.keys("ctrl-z");
    assert_rect(rig.rect(&id), [-100.0, -50.0, 120.0, 80.0]);
    rig.keys("ctrl-y");
    assert_rect(rig.rect(&id), [-70.0, -30.0, 120.0, 80.0]);

    // The bottom right handle is 4 px outside the corner.
    rig.drag([54.0, 54.0], [94.0, 74.0], none);
    assert_rect(rig.rect(&id), [-70.0, -30.0, 160.0, 100.0]);
    rig.keys("ctrl-z");
    assert_rect(rig.rect(&id), [-70.0, -30.0, 120.0, 80.0]);
    rig.keys("ctrl-y");

    // Past the opposite side it flips and stays valid.
    rig.drag([94.0, 74.0], [-170.0, -90.0], none);
    let r = rig.rect(&id);
    assert!(r[2] > 0.0 && r[3] > 0.0 && r[0] < -70.0, "{r:?}");
    rig.keys("ctrl-z");

    // The rotation handle is above the top, in the middle: a quarter turn, snapped.
    rig.drag([10.0, -56.0], [100.0, 22.0], shift());
    let angle = rig.one(&id).angle;
    assert!(
        (angle - std::f64::consts::FRAC_PI_2).abs() < 1e-6,
        "{angle}"
    );
    rig.keys("ctrl-z");
    assert_eq!(rig.one(&id).angle, 0.0);
    rig.keys("ctrl-y");
    assert!(rig.one(&id).angle > 1.5);
}

#[gpui::test]
fn marquee_shift_click_and_alt_duplicate(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let none = Modifiers::default();
    let a = rig.draw("r", [-200.0, -50.0], [-140.0, 10.0]);
    let b = rig.draw("r", [-100.0, -50.0], [-40.0, 10.0]);
    let c = rig.draw("r", [100.0, -50.0], [160.0, 10.0]);

    rig.drag([-230.0, -90.0], [20.0, 50.0], none);
    assert_eq!(rig.selected(), [a.clone(), b.clone()]);
    // Shift + click on the border of the third adds it, again takes it out.
    rig.click([100.0, -20.0], shift());
    assert_eq!(rig.selected(), [a.clone(), b.clone(), c.clone()]);
    rig.click([100.0, -20.0], shift());
    assert_eq!(rig.selected(), [a.clone(), b.clone()]);
    rig.click([60.0, 60.0], none);
    assert!(rig.selected().is_empty());

    rig.drag([100.0, -20.0], [100.0, 80.0], alt());
    assert_eq!(rig.elements().len(), 4);
    let copy = rig.elements()[3].id.clone();
    assert_eq!(rig.selected(), std::slice::from_ref(&copy));
    assert_rect(rig.rect(&c), [100.0, -50.0, 60.0, 60.0]);
    assert_rect(rig.rect(&copy), [100.0, 50.0, 60.0, 60.0]);
    rig.keys("ctrl-z");
    assert_eq!(rig.elements().len(), 3);

    // Ctrl+A, arrows and Delete.
    rig.keys("ctrl-a right right shift-down");
    assert_eq!(rig.selected().len(), 3);
    assert_rect(rig.rect(&a), [-198.0, -40.0, 60.0, 60.0]);
    // The burst is one step.
    rig.keys("ctrl-z");
    assert_rect(rig.rect(&a), [-200.0, -50.0, 60.0, 60.0]);
    rig.keys("ctrl-a backspace");
    assert!(rig.elements().is_empty());
    rig.keys("ctrl-z");
    assert_eq!(rig.elements().len(), 3);
    rig.keys("ctrl-a delete");
    assert!(rig.elements().is_empty());
}

#[gpui::test]
fn an_arrow_attaches_at_both_ends_and_follows(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let none = Modifiers::default();
    let a = rig.draw("r", [-250.0, -40.0], [-150.0, 40.0]);
    let b = rig.draw("o", [100.0, -40.0], [200.0, 40.0]);
    let arrow = rig.draw("a", [-160.0, 0.0], [110.0, 0.0]);
    let ends = |rig: &mut Rig| {
        let e = rig.one(&arrow);
        let Kind::Arrow(l) = &e.kind else {
            panic!("not an arrow");
        };
        let bound = (
            l.start.as_ref().map(|s| s.element.clone()),
            l.end.as_ref().map(|s| s.element.clone()),
        );
        (bound, e.global_point(l.points.len() - 1).unwrap())
    };
    let (bound, tip) = ends(&mut rig);
    assert_eq!(bound, (Some(a), Some(b.clone())));
    assert!(tip[0] < 100.0 && tip[0] > 70.0, "{tip:?}");

    rig.click([0.0, 120.0], none);
    // Move the ellipse by its border.
    rig.drag([200.0, 0.0], [200.0, 100.0], none);
    assert_eq!(rig.one(&b).rect.y, 60.0);
    let (bound, moved) = ends(&mut rig);
    assert!(bound.1.is_some() && moved[1] > 30.0, "{moved:?}");
    rig.keys("ctrl-z");
    assert_eq!(ends(&mut rig).1, tip);

    // Dragging its end away lets go of the shape.
    rig.click([0.0, 120.0], none);
    rig.click([0.0, 0.0], none);
    rig.click(tip, none);
    assert_eq!(rig.selected(), std::slice::from_ref(&arrow));
    rig.drag(tip, [0.0, -150.0], none);
    let (bound, free) = ends(&mut rig);
    assert_eq!(bound.1, None);
    assert!(close(free[0], 0.0) && close(free[1], -150.0), "{free:?}");
    // And dropping it on a shape takes hold again.
    rig.drag(free, [150.0, 0.0], none);
    assert_eq!(ends(&mut rig).0 .1, Some(b));
}

#[gpui::test]
fn lines_point_by_point_end_with_enter_double_click_or_escape(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let none = Modifiers::default();
    let count = |e: &Element| e.kind.points().map_or(0, <[_]>::len);
    for (i, end) in ["enter", "escape", ""].into_iter().enumerate() {
        let y = -150.0 + 100.0 * i as f64;
        rig.keys("l");
        rig.click([-200.0, y], none);
        rig.hover([-100.0, y]);
        rig.click([-100.0, y], none);
        rig.hover([-100.0, y + 50.0]);
        rig.click([-100.0, y + 50.0], none);
        rig.hover([0.0, y + 50.0]);
        if end.is_empty() {
            rig.double_click([0.0, y + 50.0]);
        } else {
            rig.click([0.0, y + 50.0], none);
            rig.keys(end);
        }
        let line = rig.elements()[i].clone();
        assert_eq!(count(&line), 4, "{end}");
        assert_eq!(rig.selected(), [line.id]);
        assert_eq!(rig.view(|v| v.tool()), Tool::Select);
        rig.keys("escape");
    }
    // Each line is one step.
    rig.keys("ctrl-z");
    assert_eq!(rig.elements().len(), 2);

    // One click and Esc leaves nothing.
    rig.keys("a");
    rig.click([50.0, 50.0], none);
    rig.keys("escape");
    assert_eq!(rig.elements().len(), 2);
}

#[gpui::test]
fn clicks_draw_nothing_and_q_or_double_click_keep_the_tool(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let none = Modifiers::default();
    for key in ["r", "d", "o"] {
        rig.keys(key);
        rig.click([0.0, 0.0], none);
        rig.drag([0.0, 0.0], [2.0, 1.0], none);
        // Out and back again.
        rig.down([0.0, 0.0], none);
        rig.to([50.0, 50.0], none);
        rig.to([1.0, 1.0], none);
        rig.up([1.0, 1.0], none);
    }
    assert!(rig.elements().is_empty());
    assert!(rig.view(|v| !v.can_undo()));

    rig.keys("r q");
    assert!(rig.cx.debug_bounds("tool-locked").is_some());
    rig.drag([-100.0, 0.0], [-50.0, 50.0], none);
    rig.drag([0.0, 0.0], [50.0, 50.0], none);
    assert_eq!(rig.elements().len(), 2);
    assert_eq!(rig.view(|v| v.tool()), Tool::Rectangle);
    rig.keys("escape");
    assert_eq!(rig.view(|v| v.tool()), Tool::Select);

    rig.click_on("tool-ellipse", 2);
    assert_eq!(
        rig.view(|v| (v.tool(), v.tool_locked())),
        (Tool::Ellipse, true)
    );
    rig.click_on("tool-diamond", 1);
    assert_eq!(
        rig.view(|v| (v.tool(), v.tool_locked())),
        (Tool::Diamond, false)
    );
    rig.click_on("canvas-undo", 1);
    assert_eq!(rig.elements().len(), 1);
    rig.click_on("canvas-redo", 1);
    assert_eq!(rig.elements().len(), 2);
}

#[gpui::test]
fn the_pencil_keeps_few_points_in_one_step(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let none = Modifiers::default();
    rig.keys("p");
    rig.down([-100.0, 0.0], none);
    for i in 1..=100 {
        rig.to([-100.0 + f64::from(i), 0.0], none);
    }
    for i in 1..=50 {
        rig.to([0.0, f64::from(i)], none);
    }
    rig.up([0.0, 50.0], none);
    let stroke = rig.elements()[0].clone();
    let points = stroke.kind.points().unwrap();
    assert!(points.len() <= 4, "{}", points.len());
    assert_rect(rig.rect(&stroke.id), [-100.0, 0.0, 100.0, 50.0]);
    assert_eq!(stroke.to_value()["simulatePressure"], true);
    rig.keys("ctrl-z");
    assert!(rig.elements().is_empty());
}

#[gpui::test]
fn the_eraser_marks_then_deletes_and_escape_restores(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let none = Modifiers::default();
    rig.draw("r", [-100.0, -40.0], [-50.0, 40.0]);
    rig.draw("r", [50.0, -40.0], [100.0, 40.0]);
    let before = rig.json();

    rig.keys("e");
    rig.down([-150.0, 0.0], none);
    rig.to([150.0, 0.0], none);
    assert_eq!(rig.elements().len(), 2, "only marked until released");
    rig.keys("escape");
    rig.up([150.0, 0.0], none);
    assert_eq!(rig.json(), before);

    rig.down([-150.0, 0.0], none);
    rig.to([150.0, 0.0], none);
    rig.up([150.0, 0.0], none);
    assert!(rig.elements().is_empty());
    assert_eq!(rig.view(|v| v.tool()), Tool::Eraser);
    rig.keys("ctrl-z");
    assert_eq!(rig.elements().len(), 2);
    rig.keys("ctrl-y");
    assert!(rig.elements().is_empty());
}

#[gpui::test]
fn escape_undoes_every_gesture(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let none = Modifiers::default();
    let id = rig.draw("r", [-100.0, -50.0], [20.0, 30.0]);
    let elements = rig.elements();
    let gestures: [(&str, Point, Point, Modifiers); 7] = [
        ("v", [-40.0, -50.0], [60.0, 60.0], none),
        ("v", [-40.0, -50.0], [60.0, 60.0], alt()),
        ("v", [24.0, 34.0], [90.0, 90.0], none),
        ("v", [-40.0, -76.0], [60.0, 0.0], none),
        ("o", [50.0, 50.0], [150.0, 120.0], none),
        ("a", [50.0, 50.0], [-40.0, -10.0], none),
        ("p", [50.0, 50.0], [150.0, 120.0], none),
    ];
    for (key, from, to, mods) in gestures {
        rig.keys("escape escape");
        rig.keys(key);
        if key == "v" {
            rig.click([-40.0, -50.0], none);
        }
        rig.down(from, mods);
        rig.to(to, mods);
        assert_ne!(rig.elements(), elements, "{key} {from:?} did nothing");
        rig.keys("escape");
        rig.up(to, mods);
        assert_eq!(rig.elements().len(), 1, "{key} {from:?}");
        assert_eq!(rig.one(&id).rect, elements[0].rect);
        assert_eq!(rig.one(&id).angle, 0.0);
    }
    // A marquee gives back the selection it started with.
    rig.keys("escape escape v");
    rig.down([-200.0, -150.0], none);
    rig.to([200.0, 150.0], none);
    assert_eq!(rig.selected(), std::slice::from_ref(&id));
    rig.keys("escape");
    rig.up([200.0, 150.0], none);
    assert!(rig.selected().is_empty());
    // The only step left is the drawing itself.
    rig.keys("ctrl-z");
    assert!(rig.elements().is_empty() && rig.view(|v| !v.can_undo()));
}
