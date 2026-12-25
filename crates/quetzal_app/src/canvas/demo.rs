//! Development (`--canvas-demo <state>`): a state to take a picture of. It drives the board from
//! inside; no input is synthesised.

use eco_canvas::{Command, ElementId, Kind};
use gpui::{point, px, Context, Window};

use super::interact::{Mods, TextAt};
use super::tool::Tool;
use super::{CanvasView, Flyout};

impl CanvasView {
    fn ids(&self, wanted: impl Fn(&Kind) -> bool) -> Vec<ElementId> {
        self.editor().map_or_else(Vec::new, |e| {
            e.scene()
                .elements()
                .iter()
                .filter(|e| wanted(&e.kind))
                .map(|e| e.id.clone())
                .collect()
        })
    }

    /// `select|one|line|rotate|text|tool|panel-text|mixed|picker|heads|menu|guides|
    /// rotated-text|convert|convert-menu`.
    pub(super) fn run_demo(&mut self, demo: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.fit(cx);
        window.focus(&self.focus);
        let shapes = self.ids(|k| matches!(k, Kind::Rectangle | Kind::Diamond | Kind::Ellipse));
        let arrows = self.ids(|k| matches!(k, Kind::Arrow(_)));
        let free = self.ids(|k| matches!(k, Kind::Text(t) if t.container.is_none()));
        let Some(first) = shapes.first().cloned() else {
            return;
        };
        match demo {
            "select" => self.set_selection(shapes.into_iter().take(2).collect(), cx),
            "one" => self.set_selection(vec![first], cx),
            "line" => self.set_selection(arrows.into_iter().take(1).collect(), cx),
            "heads" => {
                self.set_selection(arrows.into_iter().take(1).collect(), cx);
                self.open_flyout(Flyout::EndHead, cx);
            }
            "picker" => {
                self.set_selection(vec![first], cx);
                self.open_flyout(Flyout::Background, cx);
            }
            "panel-text" => self.set_selection(free.into_iter().take(1).collect(), cx),
            "mixed" => {
                let all = shapes.into_iter().chain(arrows).chain(free).collect();
                self.set_selection(all, cx);
            }
            "export" => cx.emit(super::CanvasEvent::Export),
            "export-selection" => {
                self.set_selection(shapes.into_iter().take(2).collect(), cx);
                cx.emit(super::CanvasEvent::Export);
            }
            "tool" => self.set_tool(Tool::Rectangle, false, cx),
            "pick" => {
                let at = self.middle();
                cx.emit(super::CanvasEvent::PickCard(at));
            }
            "rotate" => {
                let turn = Command::Rotate {
                    ids: vec![first.clone()],
                    by: 0.4,
                };
                let _ = self.apply(turn, cx);
                self.set_selection(vec![first], cx);
            }
            "rotated-text" => {
                for (id, by) in shapes.iter().take(2).zip([0.35, -0.3]) {
                    let turn = Command::Rotate {
                        ids: vec![id.clone()],
                        by,
                    };
                    let _ = self.apply(turn, cx);
                }
                if let Some(id) = free.first() {
                    let turn = Command::Rotate {
                        ids: vec![id.clone()],
                        by: -0.45,
                    };
                    let _ = self.apply(turn, cx);
                    self.set_selection(vec![id.clone()], cx);
                }
            }
            "convert" | "convert-menu" => {
                let all = self.ids(|_| true);
                self.set_selection(all, cx);
                cx.emit(super::CanvasEvent::Convert);
            }
            "text" => self.start_writing(TextAt::Element(first), window, cx),
            // Free text of two lines, as typed or as painted.
            "edit-free" => {
                if let Some(id) = free.into_iter().next() {
                    self.start_writing(TextAt::Element(id), window, cx);
                }
            }
            "menu" => {
                self.set_selection(vec![first], cx);
                let at = [self.origin[0] + self.size[0] * 0.55, self.origin[1] + 90.0];
                self.menu_at = Some(at);
                self.menu.open_at(point(px(at[0]), px(at[1])), window);
            }
            "guides" => {
                // The second shape, held a few units off the top of the first.
                let (Some(a), Some(b)) = (shapes.first(), shapes.get(1)) else {
                    return;
                };
                let centres = self.editor().and_then(|e| {
                    let s = e.scene();
                    Some((s.get(a)?.aabb(), s.get(b)?.aabb(), s.get(b)?.center()))
                });
                let Some((a, b, from)) = centres else {
                    return;
                };
                let to = [from[0] + 60.0, from[1] + a.y - b.y + 3.0];
                self.act(window, cx, |ui, editor, env| {
                    ui.down(editor, env, [from[0], b.y + 4.0], Mods::default(), 1);
                    ui.drag(
                        editor,
                        env,
                        [to[0], to[1] - (from[1] - b.y) + 4.0],
                        Mods::default(),
                    );
                });
            }
            _ => {}
        }
        cx.notify();
    }
}
