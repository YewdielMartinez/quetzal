//! What the pointer and keys do with the chosen tool: the selection and the gesture in progress.
//! It only talks to the [`Editor`], so it works without a window; `input` feeds it events.
//!
//! A drag is one `begin` … `commit`. Every move starts over from how the board was at `begin`
//! (`cancel`, `begin`, apply), so nothing drifts and Esc is just `cancel`.

use std::collections::HashSet;

use eco_canvas::{Command, Editor, Element, ElementId, Kind, Point, Rect, Scene, StylePatch};

use super::arrow;
use super::fit::{self, Measure};
use super::look::Look;
use super::select::{self, Frame, Handle};
use super::snap::Snapping;
use super::tool::Tool;
use crate::settings::CanvasStroke;

/// A press that moves less than this on screen is a click.
pub const CLICK_PX: f64 = 4.0;
/// Above this many elements a drag is only painted moved, and applied when released: rewriting
/// them all on every move does not fit in a frame.
pub const LIVE_MOVE: usize = 500;
/// How near on screen a click must be to a line to take it.
pub const HIT_PX: f64 = 6.0;

#[derive(Debug, Clone, Copy, Default)]
pub struct Mods {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

/// What the view knows that the gestures need.
#[derive(Clone, Copy)]
pub struct Env<'a> {
    pub zoom: f64,
    pub pen: CanvasStroke,
    pub measure: Measure<'a>,
    /// The style of what is drawn.
    pub look: &'a Look,
    /// What shows of the board: only that attracts.
    pub visible: Rect,
    pub guides: bool,
    pub grid: bool,
}

/// Where text is to be written.
#[derive(Debug, Clone, PartialEq)]
pub enum TextAt {
    /// Inside this shape or arrow, or the text itself.
    Element(ElementId),
    /// A new free text.
    Point(Point),
}

pub(super) enum Gesture {
    Move {
        ids: Vec<ElementId>,
        /// The copies Alt drags, made once.
        copies: Option<Vec<Element>>,
        /// Clicked while already selected: without moving, only it stays selected.
        clicked: Option<ElementId>,
    },
    Resize {
        ids: Vec<ElementId>,
        handle: (i8, i8),
        frame: Frame,
    },
    Rotate {
        ids: Vec<ElementId>,
        frame: Frame,
    },
    Point {
        id: ElementId,
        index: usize,
        insert: bool,
    },
    Marquee {
        base: Vec<ElementId>,
        area: Rect,
    },
    Create {
        id: ElementId,
        seed: u32,
        /// The shape the start of an arrow attaches to.
        from: Option<ElementId>,
    },
    Pencil {
        id: ElementId,
        seed: u32,
        points: Vec<Point>,
    },
    Text,
    Erase {
        last: Point,
    },
}

pub(super) struct Press {
    pub start: Point,
    /// It went beyond a click.
    pub moved: bool,
    pub gesture: Gesture,
    /// The selection before the press, for Esc.
    pub before: Vec<ElementId>,
}

/// A move not yet on the board: what it takes along, and how far.
pub struct Pending {
    pub ids: HashSet<ElementId>,
    pub by: Point,
}

impl Pending {
    pub(super) fn new(scene: &Scene, ids: &[ElementId], by: Point) -> Self {
        let mut all: HashSet<ElementId> = ids.iter().cloned().collect();
        for element in ids.iter().filter_map(|id| scene.get(id)) {
            all.extend(
                element
                    .bound
                    .iter()
                    .filter(|b| b.kind == eco_canvas::BoundKind::Text)
                    .map(|b| b.id.clone()),
            );
        }
        Self { ids: all, by }
    }
}

/// A line or arrow drawn point by point.
pub(super) struct Draft {
    pub id: ElementId,
    pub seed: u32,
    pub points: Vec<Point>,
}

#[derive(Default)]
pub struct Interaction {
    pub(super) tool: Tool,
    /// The tool stays after drawing (Q or double click).
    pub(super) locked: bool,
    pub(super) selection: Vec<ElementId>,
    /// What a click would select.
    pub(super) hover: Option<ElementId>,
    /// The handle under the pointer.
    pub(super) over: Option<Handle>,
    /// The shape an arrow end would attach to.
    pub(super) attach: Option<ElementId>,
    /// What the eraser has marked.
    pub(super) erasing: HashSet<ElementId>,
    pub(super) press: Option<Press>,
    pub(super) draft: Option<Draft>,
    /// Arrow keys are held: one undo step.
    pub(super) nudging: bool,
    /// Asked for by the press, given when it is released.
    pub(super) writing: Option<TextAt>,
    pub(super) pending: Option<Pending>,
    pub(super) snap: Snapping,
}

impl Interaction {
    pub fn tool(&self) -> Tool {
        self.tool
    }

    pub fn locked(&self) -> bool {
        self.locked
    }

    pub fn selection(&self) -> &[ElementId] {
        &self.selection
    }

    /// Something of the board is half done: it must not be replaced or saved halfway.
    pub fn busy(&self) -> bool {
        self.press.is_some() || self.draft.is_some() || self.nudging
    }

    pub fn marquee(&self) -> Option<Rect> {
        match &self.press {
            Some(Press {
                gesture: Gesture::Marquee { area, .. },
                moved: true,
                ..
            }) => Some(*area),
            _ => None,
        }
    }

    pub fn choose(&mut self, tool: Tool, locked: bool) {
        self.tool = tool;
        self.locked = locked && tool != Tool::Select;
        self.hover = None;
        self.over = None;
        self.attach = None;
        if !matches!(tool, Tool::Select | Tool::Hand) {
            self.selection.clear();
        }
    }

    /// After drawing something the tool goes back to Select, unless it is locked.
    pub(super) fn drawn(&mut self, id: ElementId) {
        self.attach = None;
        if !self.locked {
            self.tool = Tool::Select;
        }
        self.selection = vec![id];
    }

    pub fn select(&mut self, ids: Vec<ElementId>) {
        self.selection = ids;
    }

    /// Forgets what no longer exists (undo, another copy of the file).
    pub fn prune(&mut self, scene: &Scene) {
        let exists = |id: &ElementId| scene.get(id).is_some();
        self.selection.retain(exists);
        self.hover = self.hover.take().filter(exists);
        self.attach = self.attach.take().filter(exists);
    }

    pub fn select_all(&mut self, scene: &Scene) {
        self.tool = Tool::Select;
        self.locked = false;
        self.selection = scene
            .elements()
            .iter()
            .filter(|e| !e.locked)
            .filter(|e| {
                !matches!(&e.kind, Kind::Text(t)
                    if t.container.as_ref().is_some_and(|c| scene.get(c).is_some()))
            })
            .map(|e| e.id.clone())
            .collect();
    }

    /// The groups of `ids`, without repeats.
    pub(super) fn with_groups(scene: &Scene, ids: Vec<ElementId>) -> Vec<ElementId> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for id in ids {
            if seen.contains(&id) {
                continue;
            }
            for member in scene.group_members(&id) {
                if seen.insert(member.clone()) {
                    out.push(member);
                }
            }
        }
        out
    }

    /// The primary button went down on the board.
    pub fn down(&mut self, editor: &mut Editor, env: Env, at: Point, mods: Mods, clicks: usize) {
        self.end_nudge(editor);
        self.writing = None;
        if self.draft.is_some() {
            self.draft_point(editor, env, at, mods, clicks);
            return;
        }
        if self.press.is_some() {
            return;
        }
        self.hover = None;
        self.snap.clear();
        let before = self.selection.clone();
        let gesture = match self.tool {
            Tool::Hand => return,
            Tool::Select => match self.press_select(editor.scene(), env, at, mods, clicks) {
                Some(gesture) => gesture,
                None => return,
            },
            Tool::Rectangle | Tool::Diamond | Tool::Ellipse | Tool::Line | Tool::Arrow => {
                let from = (self.tool == Tool::Arrow)
                    .then(|| arrow::target(editor.scene(), at, env.zoom, &[]))
                    .flatten();
                Gesture::Create {
                    id: editor.rng().element_id(),
                    seed: editor.rng().seed(),
                    from,
                }
            }
            Tool::Pencil => Gesture::Pencil {
                id: editor.rng().element_id(),
                seed: editor.rng().seed(),
                points: vec![at],
            },
            Tool::Text => Gesture::Text,
            Tool::Eraser => Gesture::Erase { last: at },
        };
        if !matches!(self.tool, Tool::Select) {
            self.selection.clear();
        }
        let starts_at_once = matches!(gesture, Gesture::Pencil { .. } | Gesture::Erase { .. });
        self.press = Some(Press {
            start: at,
            moved: false,
            gesture,
            before,
        });
        if starts_at_once {
            self.update(editor, env, at, mods);
        }
    }

    fn press_select(
        &mut self,
        scene: &Scene,
        env: Env,
        at: Point,
        mods: Mods,
        clicks: usize,
    ) -> Option<Gesture> {
        let handle = select::handle_at(scene, &self.selection, at, env.zoom);
        let writes = !matches!(
            handle,
            Some(Handle::Size(..) | Handle::Rotate | Handle::Point(_))
        );
        if clicks >= 2 && writes {
            self.writing = Some(match arrow::holder(scene, at, env.zoom) {
                Some(id) => {
                    self.selection = vec![id.clone()];
                    TextAt::Element(id)
                }
                None => TextAt::Point(at),
            });
            return Some(Gesture::Text);
        }
        if let Some(handle) = handle {
            let ids = self.selection.clone();
            let frame = select::frame(scene, &ids)?;
            return Some(match handle {
                Handle::Size(x, y) => Gesture::Resize {
                    ids,
                    handle: (x, y),
                    frame,
                },
                Handle::Rotate => Gesture::Rotate { ids, frame },
                Handle::Point(index) => Gesture::Point {
                    id: ids.into_iter().next()?,
                    index,
                    insert: false,
                },
                Handle::Middle(i) => Gesture::Point {
                    id: ids.into_iter().next()?,
                    index: i + 1,
                    insert: true,
                },
            });
        }
        // A locked element is left to the right button.
        let hit = scene
            .hit(at, HIT_PX / env.zoom)
            .filter(|id| self.selection.contains(id) || scene.get(id).is_some_and(|e| !e.locked))
            .cloned();
        let framed = select::linear(scene, &self.selection).is_none()
            && select::frame(scene, &self.selection)
                .is_some_and(|f| f.contains(at, select::PAD_PX / env.zoom));
        let mut clicked = None;
        match hit {
            Some(id) => {
                let members = scene.group_members(&id);
                let selected = self.selection.contains(&id);
                if mods.shift {
                    if selected {
                        self.selection.retain(|s| !members.contains(s));
                        return None;
                    }
                    self.selection.extend(members);
                } else if selected {
                    clicked = Some(id);
                } else {
                    self.selection = members;
                }
            }
            // Inside the box of the selection, on nothing in particular.
            None if framed && !mods.shift => {}
            None => {
                if !mods.shift {
                    self.selection.clear();
                }
                return Some(Gesture::Marquee {
                    base: self.selection.clone(),
                    area: select::between(at, at),
                });
            }
        }
        Some(Gesture::Move {
            ids: self.selection.clone(),
            copies: None,
            clicked,
        })
    }

    /// The pointer moved with no button down. True if something to paint changed.
    pub fn hover(&mut self, editor: &mut Editor, env: Env, at: Point, mods: Mods) -> bool {
        if self.draft.is_some() {
            self.preview_draft(editor, env, at, mods);
            return true;
        }
        if self.press.is_some() {
            return false;
        }
        let scene = editor.scene();
        let over = (self.tool == Tool::Select)
            .then(|| select::handle_at(scene, &self.selection, at, env.zoom))
            .flatten();
        let hover = (self.tool == Tool::Select && over.is_none())
            .then(|| scene.hit(at, HIT_PX / env.zoom).cloned())
            .flatten()
            .filter(|id| scene.get(id).is_some_and(|e| !e.locked));
        let attach = (self.tool == Tool::Arrow)
            .then(|| arrow::target(scene, at, env.zoom, &[]))
            .flatten();
        let changed = over != self.over || hover != self.hover || attach != self.attach;
        (self.over, self.hover, self.attach) = (over, hover, attach);
        changed
    }

    /// Esc: gives up the drag, or closes the line, or goes back to Select, or clears the
    /// selection. False if there was nothing to do.
    pub fn escape(&mut self, editor: &mut Editor, env: Env) -> bool {
        if self.cancel(editor) {
        } else if self.draft.is_some() {
            self.finish_draft(editor, env);
        } else if self.tool != Tool::Select {
            self.choose(Tool::Select, false);
        } else if !self.selection.is_empty() {
            self.selection.clear();
        } else {
            return false;
        }
        true
    }

    /// Undoes the drag in progress.
    pub fn cancel(&mut self, editor: &mut Editor) -> bool {
        let Some(press) = self.press.take() else {
            return false;
        };
        editor.cancel();
        self.pending = None;
        self.snap.clear();
        self.selection = press.before;
        self.erasing.clear();
        self.attach = None;
        self.writing = None;
        true
    }

    /// Ends whatever is half done, keeping it: before saving, leaving or another command.
    pub fn settle(&mut self, editor: &mut Editor, env: Env) {
        self.end_nudge(editor);
        if self.draft.is_some() {
            self.finish_draft(editor, env);
        }
        if self.press.take().is_some() {
            self.apply_pending(editor);
            editor.commit();
            self.snap.clear();
            self.erasing.clear();
            self.attach = None;
            self.writing = None;
        }
    }

    pub(super) fn apply_pending(&mut self, editor: &mut Editor) {
        if let Some(pending) = self.pending.take() {
            let _ = editor.apply(Command::Translate {
                ids: self.selection.clone(),
                by: pending.by,
            });
        }
    }

    pub fn nudge(&mut self, editor: &mut Editor, by: Point) {
        if self.press.is_some() || self.draft.is_some() || self.selection.is_empty() {
            return;
        }
        if !self.nudging {
            editor.begin();
            self.nudging = true;
        }
        let _ = editor.apply(Command::Translate {
            ids: self.selection.clone(),
            by,
        });
    }

    pub fn end_nudge(&mut self, editor: &mut Editor) {
        if std::mem::take(&mut self.nudging) {
            editor.commit();
        }
    }

    pub fn delete(&mut self, editor: &mut Editor) {
        if self.busy() || self.selection.is_empty() {
            return;
        }
        let ids = self.selection.clone();
        let _ = editor.apply(Command::Remove(ids));
        self.prune(editor.scene());
    }

    /// A new look for the selection, texts laid out again, as one step.
    pub fn restyle(&mut self, editor: &mut Editor, env: Env, patch: StylePatch) {
        if self.selection.is_empty() {
            return;
        }
        let ids = self.selection.clone();
        editor.begin();
        let _ = editor.apply(Command::Style {
            ids: ids.clone(),
            patch,
        });
        fit::refit(editor, &ids, env.measure);
        editor.commit();
    }
}
