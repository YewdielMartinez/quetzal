//! What ties the board to the rest of the app: the targets of its cards, links that open, the
//! cards inserted and the element a search result points at. The board does not know the index:
//! it asks with events and is told with [`CanvasView::set_cards`].

use std::collections::HashMap;

use eco_canvas::{Command, ElementId, Kind, Point};
use gpui::{Context, Window};
use quetzal_vault::Card;

use super::camera::Camera;
use super::interact::HIT_PX;
use super::link::{self, NewCard};
use super::{convert, text, CanvasEvent, CanvasView};

impl CanvasView {
    /// The links whose target the board shows: cards, and shapes tied to a task.
    pub fn live_links(&self) -> Vec<String> {
        self.editor()
            .map_or_else(Vec::new, |e| link::live_links(e.scene()))
    }

    /// The tasks the selection proposes.
    pub fn pieces(&self) -> Vec<convert::Piece> {
        self.editor().map_or_else(Vec::new, |e| {
            convert::pieces(e.scene(), self.ui.selection())
        })
    }

    /// Something selected could be a task.
    pub(crate) fn convertible(&self) -> bool {
        self.editor().is_some_and(|e| {
            let scene = e.scene();
            let one = |id: &ElementId| !convert::pieces(scene, std::slice::from_ref(id)).is_empty();
            self.ui.selection().iter().any(one)
        })
    }

    pub fn has_card(&self, link: &str) -> bool {
        self.cards.contains_key(link)
    }

    #[cfg(test)]
    pub fn cards(&self) -> &HashMap<String, Card> {
        &self.cards
    }

    /// What each card shows now. The file is not written.
    pub fn set_cards(&mut self, cards: HashMap<String, Card>, cx: &mut Context<Self>) {
        if self.cards != cards {
            self.cards = cards;
            cx.notify();
        }
    }

    /// Asks for the targets when there is a card whose one is not known.
    pub(super) fn want_cards(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.editor() else {
            return;
        };
        let unknown = editor
            .scene()
            .elements()
            .iter()
            .any(|e| link::live(e).is_some_and(|l| !self.cards.contains_key(l)));
        if unknown {
            cx.emit(CanvasEvent::Links);
        }
    }

    /// The element with a link, or the card, under `at`.
    pub(super) fn linked_at(&self, at: Point) -> Option<(String, bool)> {
        let scene = self.editor()?.scene();
        let id = scene.hit(at, HIT_PX / self.camera.zoom)?;
        let element = link::holder(scene, id)?;
        let url = link::of(element)?.to_string();
        Some((url, link::is_card(element)))
    }

    /// The link of the one selected element, if it can be opened.
    pub fn selected_link(&self) -> Option<String> {
        let [id] = self.ui.selection() else {
            return None;
        };
        let element = link::holder(self.editor()?.scene(), id)?;
        link::of(element).map(str::to_owned)
    }

    pub(crate) fn open_link(&mut self, url: String, cx: &mut Context<Self>) {
        cx.emit(CanvasEvent::Open(url));
    }

    /// `(the element of the one unit selected, its link as written, it is a card)`.
    pub(super) fn selected_holder(&self) -> Option<(ElementId, Option<String>, bool)> {
        let scene = self.editor()?.scene();
        let mut holders = self
            .ui
            .selection()
            .iter()
            .filter_map(|id| link::holder(scene, id));
        let first = holders.next()?;
        holders
            .all(|e| e.id == first.id)
            .then(|| (first.id.clone(), first.link.clone(), link::is_card(first)))
    }

    /// Gives an element a link, or takes it away; one undo step. `false` for a link that could
    /// not be opened, which is not written.
    pub fn set_link(&mut self, id: ElementId, url: Option<&str>, cx: &mut Context<Self>) -> bool {
        let url = match url {
            Some(url) => match link::allowed(url) {
                Some(url) => Some(url.to_string()),
                None => return false,
            },
            None => None,
        };
        self.apply(Command::SetLink { id, link: url }, cx).is_ok()
    }

    /// The middle of what shows.
    pub fn middle(&self) -> Point {
        self.camera
            .to_world([self.size[0] / 2.0, self.size[1] / 2.0])
    }

    /// Where the pointer is on the board, else the middle of the view.
    pub fn insert_point(&self) -> Point {
        match self.pointer {
            Some(at) => self.to_world(at),
            None => self.middle(),
        }
    }

    /// Adds a card centred on `at`, selected, as one undo step.
    pub fn insert_card(
        &mut self,
        card: &NewCard,
        at: Point,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.settle(cx);
        let theme = self.theme;
        let measure =
            |line: &str, family: u32, size: f64| text::width(window, &theme, line, family, size);
        let added = self.change(cx, |ui, editor| {
            let rng = editor.rng();
            let ids = [rng.element_id(), rng.element_id()];
            let seeds = [rng.seed(), rng.seed()];
            let frame = ids[0].clone();
            let made = link::elements(card, ids, seeds, at, &measure)?;
            editor.apply(Command::Add(made)).ok()?;
            ui.choose(super::tool::Tool::Select, false);
            ui.select(vec![frame]);
            Some(())
        });
        added.flatten().is_some()
    }

    /// Centres and selects the first element whose text has the words searched, once the view
    /// has its size.
    pub fn reveal(&mut self, query: &str, cx: &mut Context<Self>) {
        let query = query.trim().to_lowercase();
        self.reveal = (!query.is_empty()).then_some(query);
        cx.notify();
    }

    /// The pending [`CanvasView::reveal`], for the frame about to be painted.
    pub(super) fn show_revealed(&mut self) {
        if self.board.is_none() || self.loading.is_some() {
            return;
        }
        let Some(query) = self.reveal.take() else {
            return;
        };
        let Some(scene) = self.editor().map(|e| e.scene()) else {
            return;
        };
        let words: Vec<&str> = query.split_whitespace().collect();
        let said = |all: bool| {
            scene.elements().iter().find(|e| {
                let Kind::Text(t) = &e.kind else {
                    return false;
                };
                let said = t.original.to_lowercase();
                if all {
                    said.contains(&query)
                } else {
                    words.iter().any(|w| said.contains(w))
                }
            })
        };
        let Some(found) = said(true).or_else(|| said(false)) else {
            return;
        };
        let Some(element) = link::holder(scene, &found.id) else {
            return;
        };
        let (id, centre) = (element.id.clone(), element.center());
        let zoom = self.camera.zoom.max(1.0);
        self.camera = Camera {
            x: centre[0] - f64::from(self.size[0]) / 2.0 / zoom,
            y: centre[1] - f64::from(self.size[1]) / 2.0 / zoom,
            zoom,
        };
        self.ui.select(vec![id]);
    }
}
