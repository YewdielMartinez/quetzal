//! The pointer and the wheel over the graph: hovering, dragging, clicking and zooming.

use gpui::{
    Context, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    ScrollWheelEvent,
};
use quetzal_graph::view::zoom_around;
use quetzal_graph::NodeKind;

use super::model;
use super::{GraphEvent, GraphView, Press, DRAG_PX};
use crate::service;

impl GraphView {
    fn local_point(&self, position: Point<Pixels>) -> [f32; 2] {
        [
            f32::from(position.x) - self.origin[0],
            f32::from(position.y) - self.origin[1],
        ]
    }

    fn node_at(&self, point: [f32; 2]) -> Option<usize> {
        let layout = self.layout();
        if layout.shown.len() != layout.radii.len() {
            return None;
        }
        let world = model::to_world(self.camera, self.size, point);
        model::hit(&layout.shown, |i| layout.radii[i], self.camera.k, world)
    }

    pub(super) fn mouse_down(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let at = self.local_point(event.position);
        let world = model::to_world(self.camera, self.size, at);
        let layout = self.layout();
        let hit = self.node_at(at);
        let node = hit.map(|i| layout.graph.nodes()[i].id.clone());
        let grab = hit.map_or([0.0; 2], |i| {
            let p = layout.shown[i];
            [p[0] - world[0], p[1] - world[1]]
        });
        self.press = Some(Press {
            node,
            start: at,
            last: at,
            grab,
            moved: false,
            clicks: event.click_count,
        });
        cx.notify();
    }

    pub(super) fn mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        over: bool,
        cx: &mut Context<Self>,
    ) {
        let at = self.local_point(event.position);
        if self.press.is_some() && event.pressed_button != Some(MouseButton::Left) {
            // The release happened where it could not be seen.
            self.release();
            cx.notify();
        }
        let camera = self.camera;
        let size = self.size;
        let Some(press) = &mut self.press else {
            let hover = over.then(|| self.node_at(at)).flatten();
            if hover != self.hover {
                self.hover = hover;
                cx.notify();
            }
            return;
        };
        if !press.moved {
            if (at[0] - press.start[0]).hypot(at[1] - press.start[1]) < DRAG_PX {
                return;
            }
            press.moved = true;
            self.auto_fit = false;
        }
        let delta = [at[0] - press.last[0], at[1] - press.last[1]];
        press.last = at;
        let Some(id) = press.node.clone() else {
            self.camera.x += delta[0];
            self.camera.y += delta[1];
            cx.notify();
            return;
        };
        let world = model::to_world(camera, size, at);
        let to = [world[0] + press.grab[0], world[1] + press.grab[1]];
        let layout = self.layout_mut();
        let index = layout.graph.index_of(&id);
        if let (Some(index), Some(sim)) = (index, &mut layout.sim) {
            sim.pin(index, to[0], to[1]);
            if let Some(shown) = layout.shown.get_mut(index) {
                *shown = to;
            }
            self.hover = Some(index);
            cx.notify();
        }
    }

    pub(super) fn unpin(&mut self, id: &str) {
        let layout = self.layout_mut();
        if let (Some(index), Some(sim)) = (layout.graph.index_of(id), &mut layout.sim) {
            sim.unpin(index);
        }
    }

    pub(super) fn mouse_up(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        if event.button != MouseButton::Left {
            return;
        }
        let Some(press) = self.press.take() else {
            return;
        };
        match press.node {
            Some(id) if press.moved => self.unpin(&id),
            Some(id) => self.clicked(id, press.clicks, cx),
            // A double click on the background brings everything back into view.
            None if !press.moved && press.clicks > 1 => self.auto_fit = true,
            None => {}
        }
        cx.notify();
    }

    fn clicked(&mut self, id: String, clicks: usize, cx: &mut Context<Self>) {
        // Nothing waits for a second click: opening first and then focusing does no harm.
        if clicks > 1 {
            self.focus_node(id, cx);
        } else {
            self.activate(id, cx);
        }
    }

    #[cfg(test)]
    pub(crate) fn board_nodes(&self) -> Vec<String> {
        let nodes = self.layout().graph.nodes();
        nodes
            .iter()
            .filter(|n| n.is_board())
            .map(|n| n.id.clone())
            .collect()
    }

    /// What a single click on a node does.
    pub(crate) fn activate(&mut self, id: String, cx: &mut Context<Self>) {
        let layout = self.layout();
        let Some(node) = layout.graph.index_of(&id).map(|i| &layout.graph.nodes()[i]) else {
            return;
        };
        match node.kind {
            NodeKind::Note
            | NodeKind::Memory
            | NodeKind::Task
            | NodeKind::Plan
            | NodeKind::Document => cx.emit(GraphEvent::OpenNote(id)),
            NodeKind::Table | NodeKind::Chat => cx.emit(GraphEvent::OpenUri(id)),
            NodeKind::Board => {
                let path = self.shared.as_ref().and_then(|shared| {
                    let vault = service::read(shared);
                    vault.board_of_node(&id).map(|b| b.path().to_path_buf())
                });
                if let Some(path) = path {
                    cx.emit(GraphEvent::OpenBoard(id, path));
                }
            }
            NodeKind::Project => {
                let name = node.label.clone();
                self.project
                    .update(cx, |select, cx| select.select_value(&name, cx));
                self.choices.project = Some(name);
                self.changed(cx);
            }
            NodeKind::Tag => self.focus_node(id, cx),
            NodeKind::Attachment => {
                let label = node.label.clone();
                let path = self.shared.as_ref().and_then(|shared| {
                    service::read(shared)
                        .attachments()
                        .find(|a| a.rel_path == label)
                        .map(|a| a.path.clone())
                });
                // Shown in its folder, never run.
                if let Some(path) = path {
                    cx.reveal_path(&path);
                }
            }
        }
    }

    pub(super) fn scroll(&mut self, event: &ScrollWheelEvent, cx: &mut Context<Self>) {
        let dy = f32::from(event.delta.pixel_delta(gpui::px(20.0)).y);
        if dy == 0.0 {
            return;
        }
        let at = self.local_point(event.position);
        self.camera = zoom_around(
            self.camera,
            (dy * 0.0025).exp(),
            at[0] - self.size[0] / 2.0,
            at[1] - self.size[1] / 2.0,
        );
        self.auto_fit = false;
        self.hover = self.node_at(at);
        cx.notify();
    }
}
