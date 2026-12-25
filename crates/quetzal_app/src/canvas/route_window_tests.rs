//! A new right angled arrow with both ends free goes around the shapes.

use eco_canvas::{Kind, Point};
use gpui::{Modifiers, TestAppContext};

use super::look::ArrowType;
use super::tool_tests::board;
use crate::tasks::window_tests::Rig;

impl Rig<'_> {
    fn elbow_arrows(&mut self) {
        self.app.update(self.cx, |app, cx| {
            app.canvas.view.update(cx, |view, _| {
                view.prefs.look.arrow = ArrowType::Elbow;
            });
        });
    }

    fn path_of_last(&mut self) -> Vec<Point> {
        let arrow = self.elements().pop().expect("arrow");
        let Kind::Arrow(line) = &arrow.kind else {
            panic!("not an arrow");
        };
        assert!(line.start.is_none() && line.end.is_none());
        (0..line.points.len())
            .filter_map(|i| arrow.global_point(i))
            .collect()
    }
}

/// Right angled, from `from` to `to`, and never inside the box from -40 to 40.
fn assert_goes_around(path: &[Point], from: Point, to: Point) {
    let near = |a: Point, b: Point| (a[0] - b[0]).hypot(a[1] - b[1]) < 1.5;
    assert!(
        near(path[0], from) && near(path[path.len() - 1], to),
        "{path:?}"
    );
    for w in path.windows(2) {
        let [a, b] = [w[0], w[1]];
        assert!((a[0] - b[0]).abs() < 1e-6 || (a[1] - b[1]).abs() < 1e-6);
        let crosses = a[0].min(b[0]) < 40.0
            && a[0].max(b[0]) > -40.0
            && a[1].min(b[1]) < 40.0
            && a[1].max(b[1]) > -40.0;
        assert!(!crosses, "{path:?}");
    }
}

#[gpui::test]
fn a_dragged_arrow_goes_around_and_one_undo_removes_it(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    rig.draw("r", [-40.0, -40.0], [40.0, 40.0]);
    rig.elbow_arrows();
    rig.draw("a", [-200.0, 0.0], [200.0, 0.0]);
    assert_eq!(rig.elements().len(), 2);
    assert_goes_around(&rig.path_of_last(), [-200.0, 0.0], [200.0, 0.0]);
    rig.keys("ctrl-z");
    assert_eq!(rig.elements().len(), 1);
    rig.keys("ctrl-y");
    assert_goes_around(&rig.path_of_last(), [-200.0, 0.0], [200.0, 0.0]);
}

#[gpui::test]
fn an_arrow_of_two_clicks_goes_around_too(cx: &mut TestAppContext) {
    let mut rig = board(cx);
    rig.draw("r", [-40.0, -40.0], [40.0, 40.0]);
    rig.elbow_arrows();
    rig.keys("a");
    rig.click([-200.0, 0.0], Modifiers::default());
    rig.double_click([200.0, 0.0]);
    assert_eq!(rig.elements().len(), 2);
    assert_goes_around(&rig.path_of_last(), [-200.0, 0.0], [200.0, 0.0]);
    rig.keys("ctrl-z");
    assert_eq!(rig.elements().len(), 1);
}
