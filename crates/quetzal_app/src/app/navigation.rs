//! The places of the sidebar: notes, tasks, plans, boards and the graph.

use super::QuetzalApp;
use gpui::{Context, Window};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nav {
    Notes,
    Tasks,
    Plans,
    Canvases,
    Graph,
}

impl Nav {
    pub const ALL: [Self; 5] = [
        Self::Notes,
        Self::Tasks,
        Self::Plans,
        Self::Canvases,
        Self::Graph,
    ];
}

impl QuetzalApp {
    /// The place on screen.
    pub fn current_nav(&self) -> Nav {
        if self.tasks.open {
            Nav::Tasks
        } else if self.graph_open {
            Nav::Graph
        } else if self.canvas.open {
            Nav::Canvases
        } else if self.plans_open {
            Nav::Plans
        } else {
            Nav::Notes
        }
    }

    /// The note on screen: the active tab only while Notas is what shows.
    pub fn shown_note(&self) -> Option<&quetzal_vault::NoteId> {
        let notes = self.current_nav() == Nav::Notes && self.settings_view.is_none();
        self.tabs.active().filter(|_| notes).map(|t| &t.id)
    }

    pub fn go_to(&mut self, nav: Nav, window: &mut Window, cx: &mut Context<Self>) {
        match nav {
            Nav::Tasks if self.tasks.open && self.settings_view.is_none() => {
                // Again on the current place: back from the open task to the board.
                if self.tasks.detail.is_some() {
                    self.close_detail(window, cx);
                }
            }
            Nav::Tasks => self.open_tasks(None, window, cx),
            Nav::Graph => {
                if !self.graph_open || self.settings_view.is_some() {
                    self.toggle_graph(window, cx);
                }
            }
            Nav::Canvases => {
                if !self.close_tasks(window, cx) {
                    return;
                }
                self.save_active(cx);
                self.close_completion(cx);
                // Again on the current place: back from the board to the list.
                let again = self.current_nav() == Nav::Canvases && self.settings_view.is_none();
                self.settings_view = None;
                self.graph_open = false;
                self.graph.update(cx, |g, _| g.release());
                self.plans_open = false;
                self.canvas.open = true;
                self.tasks.menu = None;
                if again {
                    self.show_canvas_list(window, cx);
                } else {
                    self.canvas.view.update(cx, |view, cx| view.check_disk(cx));
                    self.reload_canvases(cx);
                    self.focus_editor(window, cx);
                    self.refresh_cards(cx);
                }
            }
            Nav::Notes | Nav::Plans => {
                if !self.close_tasks(window, cx) {
                    return;
                }
                self.save_active(cx);
                self.close_completion(cx);
                self.settings_view = None;
                self.graph_open = false;
                self.graph.update(cx, |g, _| g.release());
                self.plans_open = nav == Nav::Plans;
                self.leave_canvases(cx);
                self.tasks.menu = None;
                self.reload_plans(cx);
                self.focus_editor(window, cx);
            }
        }
        cx.notify();
    }
}
