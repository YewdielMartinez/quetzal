//! The properties panel: what it shows, what a choice changes and what is remembered.

use eco_canvas::{ElementId, FillStyle, Kind};
use gpui::{Modifiers, MouseButton, TestAppContext};

use super::board;
use crate::canvas::props::{Choice, Shown};
use crate::canvas::tool::Tool;
use crate::canvas::CanvasView;
use crate::settings::CanvasStroke;
use crate::tasks::window_tests::Rig;

impl Rig<'_> {
    pub(super) fn with_view(
        &mut self,
        f: impl FnOnce(&mut CanvasView, &mut gpui::Window, &mut gpui::Context<CanvasView>),
    ) {
        self.app.update_in(self.cx, |app, window, cx| {
            app.canvas.view.update(cx, |view, cx| f(view, window, cx));
        });
        self.cx.run_until_parked();
    }

    pub(super) fn choose(&mut self, choice: Choice) {
        self.with_view(|view, window, cx| view.choose(choice, window, cx));
    }

    pub(super) fn select(&mut self, ids: &[&ElementId]) {
        let ids = ids.iter().map(|id| (*id).clone()).collect();
        self.with_view(|view, _, cx| view.set_selection(ids, cx));
    }

    fn shown(&mut self, id: &str) -> bool {
        self.view(|v| v.drawn.borrow().iter().any(|d| d == id))
    }

    fn sections(&mut self) -> Vec<&'static str> {
        [
            "section-stroke",
            "section-background",
            "section-fill",
            "section-width",
            "section-line",
            "section-sloppiness",
            "section-corners",
            "section-arrow",
            "section-font",
            "section-size",
            "section-align",
            "section-opacity",
            "section-layers",
            "section-arrange",
            "section-actions",
        ]
        .into_iter()
        .filter(|s| self.shown(s))
        .collect()
    }
}

#[gpui::test]
fn sections_follow_the_tool_and_the_selection(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    assert!(
        !rig.shown("canvas-panel"),
        "nothing selected, nothing to draw"
    );
    rig.keys("r");
    assert_eq!(
        rig.sections(),
        [
            "section-stroke",
            "section-background",
            "section-width",
            "section-line",
            "section-sloppiness",
            "section-corners",
            "section-opacity",
        ]
    );
    rig.keys("t");
    let text = rig.sections();
    assert!(text.contains(&"section-font") && text.contains(&"section-size"));
    assert!(!text.contains(&"section-width") && !text.contains(&"section-background"));
    rig.keys("escape");

    let rect = rig.draw("r", [-200.0, -100.0], [-100.0, -20.0]);
    let arrow = rig.draw("a", [0.0, 0.0], [80.0, 40.0]);
    rig.select(&[&arrow]);
    let found = rig.sections();
    for wanted in ["section-arrow", "section-layers", "section-actions"] {
        assert!(found.contains(&wanted), "{wanted}");
    }
    assert!(
        !found.contains(&"section-background") && !found.contains(&"section-corners"),
        "{found:?}"
    );
    assert!(!found.contains(&"section-arrange"));
    rig.select(&[&rect, &arrow]);
    assert!(rig.shown("section-arrange"));
    assert!(rig.shown("act-align-left") && !rig.shown("act-distribute-h"));
    let third = rig.draw("o", [100.0, 60.0], [160.0, 120.0]);
    rig.select(&[&rect, &arrow, &third]);
    assert!(rig.shown("act-distribute-h") && rig.shown("act-distribute-v"));
    // The panel stays between the tools and the zoom.
    let panel = rig.cx.debug_bounds("canvas-panel").unwrap();
    let tools = rig.cx.debug_bounds("canvas-toolbar").unwrap();
    let zoom = rig.cx.debug_bounds("canvas-zoom").unwrap();
    assert!(panel.top() >= tools.bottom() && panel.bottom() <= zoom.top());
}

#[gpui::test]
fn mixed_values_are_shown_as_mixed(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let a = rig.draw("r", [-200.0, -100.0], [-100.0, -20.0]);
    let b = rig.draw("r", [0.0, 0.0], [100.0, 80.0]);
    rig.select(&[&a]);
    rig.choose(Choice::Width(4));
    rig.choose(Choice::Opacity(50));
    rig.select(&[&a, &b]);
    let props = rig.view(|v| v.properties()).unwrap();
    assert_eq!(props.width, Shown::Mixed);
    assert_eq!(props.opacity, Shown::Mixed);
    assert_eq!(props.stroke, Shown::One("#1e1e1e".into()));
    assert_eq!(props.fill, Shown::Hidden, "nothing is filled");
    assert_eq!(props.units, 2);
}

#[gpui::test]
fn a_choice_restyles_the_selection_and_what_comes_next(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let a = rig.draw("r", [-200.0, -100.0], [-100.0, -20.0]);
    rig.select(&[&a]);
    rig.click_on("prop-stroke-1", 1);
    rig.click_on("prop-bg-1", 1);
    rig.click_on("prop-fill-hachure", 1);
    rig.click_on("prop-width-4", 1);
    rig.click_on("prop-line-dashed", 1);
    rig.click_on("prop-sharp", 1);
    let e = rig.one(&a);
    assert_eq!(e.style.stroke_color, "#e03131");
    assert_eq!(e.style.background_color, "#ffc9c9");
    assert_eq!(e.style.fill_style, FillStyle::Hachure);
    assert_eq!(e.style.stroke_width, 4.0);
    assert_eq!(e.style.roundness, None);
    // The keys stay with the board, and each choice is one step.
    rig.keys("ctrl-z");
    assert!(rig.one(&a).style.roundness.is_some());

    let b = rig.draw("r", [0.0, 0.0], [100.0, 80.0]);
    let e = rig.one(&b);
    assert_eq!(
        (e.style.stroke_color.as_str(), e.style.stroke_width),
        ("#e03131", 4.0)
    );
    assert_eq!(e.style.fill_style, FillStyle::Hachure);
    // With nothing selected only what is drawn next changes.
    let before = rig.json();
    rig.keys("o");
    rig.click_on("prop-stroke-2", 1);
    assert_eq!(rig.json(), before);
    rig.drag([150.0, 100.0], [200.0, 150.0], Modifiers::default());
    assert_eq!(rig.elements().last().unwrap().style.stroke_color, "#2f9e44");
}

#[gpui::test]
fn the_style_is_remembered_in_the_settings(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    rig.keys("a");
    rig.click_on("prop-arrow-elbow", 1);
    rig.click_on("prop-head-start", 1);
    rig.click_on("head-bar", 1);
    rig.click_on("prop-clean", 1);
    let saved = rig
        .app
        .read_with(rig.cx, |app, _| app.settings.canvas.clone());
    assert_eq!(saved.look.start_head, "bar");
    assert_eq!(saved.look.arrow, crate::canvas::look::ArrowType::Elbow);
    let text = serde_json::to_string(&saved).unwrap();
    assert_eq!(
        serde_json::from_str::<crate::canvas::look::CanvasPrefs>(&text).unwrap(),
        saved
    );
    assert_eq!(rig.view(|v| v.pen()), CanvasStroke::Clean);

    rig.keys("a");
    rig.drag([0.0, 0.0], [120.0, 60.0], Modifiers::default());
    let arrow = rig.elements().pop().unwrap();
    let Kind::Arrow(line) = &arrow.kind else {
        panic!("arrow");
    };
    assert!(line.elbowed);
    // Routed when it is released: with nothing in the way, one bend.
    assert_eq!(line.points.len(), 3, "right angles");
    assert_eq!(line.start_head, eco_canvas::Head::Bar);
    // And straightened again from the panel.
    rig.click_on("prop-arrow-straight", 1);
    let arrow = rig.elements().pop().unwrap();
    assert_eq!(arrow.kind.points().unwrap().len(), 2);
    assert_eq!(arrow.style.roundness, None);
}

#[gpui::test]
fn dragging_the_opacity_slider_is_one_undo_step(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let a = rig.draw("r", [0.0, 0.0], [100.0, 80.0]);
    let bounds = rig.cx.debug_bounds("prop-opacity").unwrap();
    let at = |t: f32| gpui::point(bounds.left() + bounds.size.width * t, bounds.center().y);
    let none = Modifiers::default();
    rig.cx.simulate_mouse_down(at(0.9), MouseButton::Left, none);
    for t in [0.7, 0.5, 0.3] {
        rig.cx
            .simulate_mouse_move(at(t), Some(MouseButton::Left), none);
    }
    rig.cx.simulate_mouse_up(at(0.3), MouseButton::Left, none);
    rig.cx.run_until_parked();
    let opacity = rig.one(&a).style.opacity;
    assert!(opacity < 60.0, "{opacity}");
    rig.keys("ctrl-z");
    assert_eq!(rig.one(&a).style.opacity, 100.0);
    assert_eq!(rig.elements().len(), 1, "the drawing is still there");
    rig.rest();
    assert!(!rig.view(|v| v.is_dirty()), "it saves afterwards");
}

#[gpui::test]
fn the_picker_offers_shades_and_any_colour(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let a = rig.draw("r", [0.0, 0.0], [100.0, 80.0]);
    rig.click_on("prop-bg-more", 1);
    rig.click_on("hue-6", 1);
    rig.click_on("shade-3", 1);
    assert_eq!(rig.one(&a).style.background_color, "#228be6");
    // A drag over the colour area is one step.
    let area = rig.cx.debug_bounds("canvas-color-area").unwrap();
    let none = Modifiers::default();
    rig.cx
        .simulate_mouse_down(area.center(), MouseButton::Left, none);
    for by in [10.0, 20.0, 30.0] {
        let to = area.center() + gpui::point(gpui::px(by), gpui::px(by / 2.0));
        rig.cx
            .simulate_mouse_move(to, Some(MouseButton::Left), none);
    }
    rig.cx
        .simulate_mouse_up(area.center(), MouseButton::Left, none);
    rig.cx.run_until_parked();
    assert_ne!(rig.one(&a).style.background_color, "#228be6");
    rig.with_view(|view, _, cx| view.undo(cx));
    assert_eq!(rig.one(&a).style.background_color, "#228be6");
    // Esc closes the picker first, then clears the selection.
    rig.with_view(|view, window, _| window.focus(&view.focus));
    rig.keys("escape");
    assert!(!rig.shown("canvas-flyout") && !rig.selected().is_empty());
}

#[gpui::test]
fn text_choices_change_the_text_inside_a_shape(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    let id = rig.draw("r", [-150.0, -60.0], [150.0, 60.0]);
    rig.keys("enter");
    rig.cx.simulate_input("Hola");
    rig.keys("escape");
    rig.select(&[&id]);
    for wanted in ["section-font", "section-size", "section-align"] {
        assert!(rig.shown(wanted), "{wanted}");
    }
    assert!(rig.shown("prop-valign-top"));
    rig.click_on("prop-size-36", 1);
    rig.click_on("prop-font-code", 1);
    rig.click_on("prop-align-left", 1);
    rig.click_on("prop-valign-top", 1);
    let text = rig.elements().pop().unwrap();
    let Kind::Text(t) = &text.kind else {
        panic!("text");
    };
    assert_eq!((t.font_size, t.font_family), (36.0, 8));
    assert_eq!(t.align, eco_canvas::TextAlign::Left);
    assert_eq!(t.vertical, eco_canvas::VerticalAlign::Top);
    let shape = rig.one(&id).local_bounds();
    assert!(text.rect.x - shape.x < 10.0 && text.rect.y - shape.y < 10.0);
    rig.keys("t");
    assert_eq!(rig.view(|v| v.tool()), Tool::Text);
    assert!(rig.view(|v| v.properties()).unwrap().size.is(&36.0));
}
