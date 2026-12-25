//! What a gesture does to the board while the pointer moves and when it is released.

use eco_canvas::{Command, Editor, ElementId, End, Kind, Point};

use super::arrow;
use super::draw;
use super::fit;
use super::interact::{
    Draft, Env, Gesture, Interaction, Mods, Pending, Press, TextAt, CLICK_PX, HIT_PX, LIVE_MOVE,
};
use super::look;
use super::select::{self, between, distance};
use super::tool::Tool;

/// The end of a linear element that point `index` of `count` is.
fn end_of(index: usize, count: usize) -> Option<End> {
    if index == 0 {
        Some(End::Start)
    } else if index + 1 == count {
        Some(End::End)
    } else {
        None
    }
}

fn bind(editor: &mut Editor, id: &ElementId, end: End, to: Option<ElementId>) {
    // A shape that cannot be attached to leaves the end loose.
    let _ = editor.apply(Command::Bind {
        arrow: id.clone(),
        end,
        to,
    });
}

/// Starts the step over from how the board was.
fn restart(editor: &mut Editor) {
    editor.cancel();
    editor.begin();
}

/// Sends a new right angled arrow with both ends free around what is in its way. An attached one
/// was routed when it was bound.
fn route_free(editor: &mut Editor, id: &ElementId) {
    let Some(Kind::Arrow(line)) = editor.scene().get(id).map(|e| &e.kind) else {
        return;
    };
    let (true, None, None) = (line.elbowed, &line.start, &line.end) else {
        return;
    };
    let (Some(&a), Some(&b)) = (line.points.first(), line.points.last()) else {
        return;
    };
    // The bends are only worked out again when an end moves: move one, then put it back.
    for points in [vec![a, [b[0] + 1.0, b[1]]], arrow::orthogonal(a, b)] {
        let _ = editor.apply(Command::SetPoints {
            id: id.clone(),
            points,
        });
    }
}

/// Adds the line or arrow through `points`, attaching the ends that are on shapes.
fn add_path(
    editor: &mut Editor,
    env: Env,
    tool: Tool,
    id: &ElementId,
    seed: u32,
    points: &[Point],
    from: Option<ElementId>,
) -> Option<ElementId> {
    let elbowed = tool == Tool::Arrow && env.look.arrow == look::ArrowType::Elbow;
    let bent;
    let points = match points {
        &[a, b] if elbowed => {
            bent = arrow::orthogonal(a, b);
            &bent[..]
        }
        points => points,
    };
    let mut element = draw::path(tool, id.clone(), points, env.pen, seed);
    look::dress(&mut element, env.look);
    if editor.apply(Command::Add(vec![element])).is_err() || tool != Tool::Arrow {
        return None;
    }
    let to = points
        .last()
        .and_then(|&p| arrow::target(editor.scene(), p, env.zoom, std::slice::from_ref(id)))
        .filter(|to| Some(to) != from.as_ref());
    if from.is_some() {
        bind(editor, id, End::Start, from);
    }
    if to.is_some() {
        bind(editor, id, End::End, to.clone());
    }
    to
}

impl Interaction {
    /// The pointer moved with the button down.
    pub fn drag(&mut self, editor: &mut Editor, env: Env, at: Point, mods: Mods) {
        let Some(press) = &mut self.press else {
            return;
        };
        if !press.moved && distance(press.start, at) * env.zoom < CLICK_PX {
            // A stroke follows even the smallest move.
            if !matches!(
                press.gesture,
                Gesture::Pencil { .. } | Gesture::Erase { .. }
            ) {
                return;
            }
        } else {
            press.moved = true;
        }
        self.update(editor, env, at, mods);
    }

    pub(super) fn update(&mut self, editor: &mut Editor, env: Env, at: Point, mods: Mods) {
        let Some(mut press) = self.press.take() else {
            return;
        };
        let start = press.start;
        match &mut press.gesture {
            Gesture::Move { ids, copies, .. } => {
                let mut by = [at[0] - start[0], at[1] - start[1]];
                if mods.shift {
                    let axis = usize::from(by[0].abs() >= by[1].abs());
                    by[axis] = 0.0;
                }
                let large = !mods.alt && ids.len() > LIVE_MOVE;
                // Copies made while Alt was held go; the guides see the board as it was.
                if !large || copies.is_some() {
                    restart(editor);
                }
                by = self.snap.moved(editor.scene(), ids, env, by, mods.ctrl);
                if mods.shift {
                    let axis = usize::from(by[0].abs() >= by[1].abs());
                    by[axis] = 0.0;
                }
                if large {
                    self.selection.clone_from(ids);
                    match &mut self.pending {
                        Some(pending) => pending.by = by,
                        None => self.pending = Some(Pending::new(editor.scene(), ids, by)),
                    }
                    self.press = Some(press);
                    return;
                }
                self.pending = None;
                if mods.alt {
                    let copies = copies.get_or_insert_with(|| editor.copies(ids, [0.0, 0.0]));
                    let placed: Vec<_> = copies
                        .iter()
                        .cloned()
                        .map(|mut e| {
                            e.rect.x += by[0];
                            e.rect.y += by[1];
                            e
                        })
                        .collect();
                    let added: Vec<ElementId> = placed.iter().map(|e| e.id.clone()).collect();
                    if editor.apply(Command::Add(placed)).is_ok() {
                        let scene = editor.scene();
                        self.selection = added
                            .into_iter()
                            .filter(|id| {
                                !matches!(scene.get(id).map(|e| &e.kind),
                                    Some(Kind::Text(t)) if t.container.is_some())
                            })
                            .collect();
                    }
                } else {
                    self.selection.clone_from(ids);
                    let _ = editor.apply(Command::Translate {
                        ids: ids.clone(),
                        by,
                    });
                }
            }
            Gesture::Resize { ids, handle, frame } => {
                restart(editor);
                // Text keeps its proportions.
                let text = ids.iter().any(|id| {
                    matches!(editor.scene().get(id).map(|e| &e.kind),
                        Some(Kind::Text(t)) if t.container.is_none())
                });
                // A picture keeps its own unless Shift frees it.
                let picture = ids.iter().any(|id| {
                    matches!(
                        editor.scene().get(id).map(|e| &e.kind),
                        Some(Kind::Image(_))
                    )
                });
                let keep = text || (mods.shift != picture);
                let sized = select::resize(*frame, *handle, start, at, keep);
                // Guides are for upright boxes, and would break kept proportions.
                let to = if frame.angle == 0.0 && !keep {
                    self.snap
                        .resized(editor.scene(), ids, env, sized.to, *handle, mods.ctrl)
                } else {
                    self.snap.clear();
                    sized.to
                };
                let _ = editor.apply(Command::Resize {
                    ids: ids.clone(),
                    from: frame.rect,
                    to,
                });
                // A flip turns the angle around; the frame keeps the one it had.
                if sized.mirrored && frame.angle != 0.0 {
                    let _ = editor.apply(Command::Rotate {
                        ids: ids.clone(),
                        by: 2.0 * frame.angle,
                    });
                }
                fit::refit(editor, ids, env.measure);
            }
            Gesture::Rotate { ids, frame } => {
                restart(editor);
                let pivot = select::center(frame.rect);
                let by = select::turn(pivot, start, at, frame.angle, mods.shift);
                let _ = editor.apply(Command::Rotate {
                    ids: ids.clone(),
                    by,
                });
            }
            Gesture::Point { id, index, insert } => {
                restart(editor);
                if let Some(element) = editor.scene().get(id).cloned() {
                    let count = element.kind.points().map_or(0, <[_]>::len) + usize::from(*insert);
                    let end = matches!(element.kind, Kind::Arrow(_))
                        .then(|| end_of(*index, count))
                        .flatten();
                    let mut to = at;
                    if mods.shift {
                        let next = if *index == 0 { 1 } else { *index - 1 };
                        if let Some(from) = element.global_point(next) {
                            to = draw::snap_angle(from, at);
                        }
                    }
                    let mut points = arrow::moved(&element, *index, *insert, to);
                    // The bends of an elbow arrow follow its ends.
                    if matches!(&element.kind, Kind::Arrow(l) if l.elbowed) {
                        if let (Some(&a), Some(&b)) = (points.first(), points.last()) {
                            points = arrow::orthogonal(a, b);
                        }
                    }
                    self.attach = None;
                    if let Some(end) = end {
                        bind(editor, id, end, None);
                        self.attach =
                            arrow::target(editor.scene(), to, env.zoom, std::slice::from_ref(id));
                    }
                    let _ = editor.apply(Command::SetPoints {
                        id: id.clone(),
                        points,
                    });
                }
            }
            Gesture::Marquee { base, area } => {
                *area = between(start, at);
                let mut ids = base.clone();
                ids.extend(editor.scene().inside(*area));
                self.selection = Self::with_groups(editor.scene(), ids);
            }
            Gesture::Create { id, seed, from } => {
                restart(editor);
                match self.tool {
                    Tool::Arrow | Tool::Line => {
                        let to = if mods.shift {
                            draw::snap_angle(start, at)
                        } else {
                            at
                        };
                        let points = [start, to];
                        self.attach =
                            add_path(editor, env, self.tool, id, *seed, &points, from.clone());
                    }
                    tool => {
                        let rect = draw::drag_box(start, at, mods.shift, mods.ctrl);
                        let mut element = draw::shape(tool, id.clone(), rect, env.pen, *seed);
                        look::dress(&mut element, env.look);
                        let _ = editor.apply(Command::Add(vec![element]));
                    }
                }
            }
            Gesture::Pencil { id, seed, points } => {
                if points
                    .last()
                    .is_none_or(|&p| distance(p, at) * env.zoom >= 1.0)
                    && distance(start, at) > 0.0
                {
                    points.push(at);
                }
                restart(editor);
                let mut element = draw::freehand(id.clone(), points, env.pen, *seed);
                look::dress(&mut element, env.look);
                let _ = editor.apply(Command::Add(vec![element]));
            }
            Gesture::Text => {}
            Gesture::Erase { last } => {
                let steps = (distance(*last, at) * env.zoom / 4.0).ceil().max(1.0);
                let scene = editor.scene();
                for i in 0..=steps as usize {
                    let t = i as f64 / steps;
                    let p = [
                        last[0] + (at[0] - last[0]) * t,
                        last[1] + (at[1] - last[1]) * t,
                    ];
                    if let Some(id) = scene.hit(p, HIT_PX / env.zoom) {
                        if !self.erasing.contains(id) {
                            let members = scene.group_members(id);
                            self.erasing.extend(
                                members
                                    .into_iter()
                                    .filter(|m| scene.get(m).is_some_and(|e| !e.locked)),
                            );
                        }
                    }
                }
                *last = at;
            }
        }
        self.press = Some(press);
    }

    /// The button was released. Returns where to write text, if the press asked for it.
    pub fn up(&mut self, editor: &mut Editor, env: Env, at: Point, mods: Mods) -> Option<TextAt> {
        if self.press.as_ref().is_some_and(|p| p.moved) {
            self.update(editor, env, at, mods);
        }
        let Press {
            start,
            moved,
            gesture,
            ..
        } = self.press.take()?;
        self.snap.clear();
        match gesture {
            Gesture::Move { clicked, .. } => {
                self.apply_pending(editor);
                editor.commit();
                if let Some(id) = clicked.filter(|_| !moved) {
                    self.selection = editor.scene().group_members(&id);
                }
            }
            Gesture::Resize { .. } | Gesture::Rotate { .. } => editor.commit(),
            Gesture::Point { id, index, .. } => {
                if moved {
                    let count = editor
                        .scene()
                        .get(&id)
                        .and_then(|e| e.kind.points())
                        .map_or(0, <[_]>::len);
                    let arrow = matches!(
                        editor.scene().get(&id).map(|e| &e.kind),
                        Some(Kind::Arrow(_))
                    );
                    if let (Some(end), Some(to), true) =
                        (end_of(index, count), self.attach.take(), arrow)
                    {
                        bind(editor, &id, end, Some(to));
                    }
                }
                editor.commit();
                self.attach = None;
            }
            Gesture::Marquee { .. } => {}
            Gesture::Create { id, seed, from } => {
                // Too small to see: as if it had not been drawn.
                let seen = editor.scene().get(&id).is_some_and(|e| {
                    let b = e.local_bounds();
                    let [w, h] = [b.w * env.zoom, b.h * env.zoom];
                    if e.kind.points().is_some() {
                        w.hypot(h) >= CLICK_PX
                    } else {
                        w.min(h) >= 1.0 && w.max(h) >= CLICK_PX
                    }
                });
                if moved && seen {
                    route_free(editor, &id);
                    editor.commit();
                    self.drawn(id);
                    return None;
                }
                editor.cancel();
                if !moved && matches!(self.tool, Tool::Arrow | Tool::Line) {
                    // A click: the points come one by one.
                    editor.begin();
                    self.draft = Some(Draft {
                        id,
                        seed,
                        points: vec![start],
                    });
                    self.attach = from;
                } else {
                    self.attach = None;
                }
            }
            Gesture::Pencil {
                id,
                seed,
                mut points,
            } => {
                if points.last() != Some(&at) && distance(start, at) > 0.0 {
                    points.push(at);
                }
                let mut points = draw::simplify(&points, 0.5 / env.zoom);
                if points.len() == 1 {
                    // A dot.
                    points.push([points[0][0] + 0.1, points[0][1]]);
                }
                restart(editor);
                let mut element = draw::freehand(id.clone(), &points, env.pen, seed);
                look::dress(&mut element, env.look);
                let _ = editor.apply(Command::Add(vec![element]));
                editor.commit();
                self.drawn(id);
                if self.tool == Tool::Select {
                    self.selection.clear();
                }
            }
            Gesture::Text => {
                let writing = self.writing.take().or_else(|| {
                    Some(match arrow::holder(editor.scene(), start, env.zoom) {
                        Some(id) => TextAt::Element(id),
                        None => TextAt::Point(start),
                    })
                });
                if !self.locked {
                    self.tool = Tool::Select;
                }
                return writing;
            }
            Gesture::Erase { .. } => {
                if !self.erasing.is_empty() {
                    let ids = self.erasing.drain().collect();
                    let _ = editor.apply(Command::Remove(ids));
                    self.prune(editor.scene());
                }
            }
        }
        None
    }

    /// A click while a line is drawn point by point; a double click ends it.
    pub(super) fn draft_point(
        &mut self,
        editor: &mut Editor,
        env: Env,
        at: Point,
        mods: Mods,
        clicks: usize,
    ) {
        if clicks >= 2 {
            self.finish_draft(editor, env);
            return;
        }
        let Some(draft) = &mut self.draft else {
            return;
        };
        let Some(&last) = draft.points.last() else {
            return;
        };
        let to = if mods.shift {
            draw::snap_angle(last, at)
        } else {
            at
        };
        if distance(last, to) * env.zoom >= CLICK_PX {
            draft.points.push(to);
        }
        self.preview_draft(editor, env, at, mods);
    }

    /// The line so far and on to the pointer.
    pub(super) fn preview_draft(&mut self, editor: &mut Editor, env: Env, at: Point, mods: Mods) {
        let from = self.draft_start(editor, env);
        let tool = self.tool;
        let Some(draft) = &self.draft else {
            return;
        };
        let Some(&last) = draft.points.last() else {
            return;
        };
        let to = if mods.shift {
            draw::snap_angle(last, at)
        } else {
            at
        };
        let mut points = draft.points.clone();
        if distance(last, to) > 0.0 {
            points.push(to);
        }
        restart(editor);
        self.attach = (points.len() > 1)
            .then(|| add_path(editor, env, tool, &draft.id, draft.seed, &points, from))
            .flatten();
    }

    /// The shape the first point of the draft is on.
    fn draft_start(&self, editor: &mut Editor, env: Env) -> Option<ElementId> {
        let draft = self.draft.as_ref()?;
        if self.tool != Tool::Arrow {
            return None;
        }
        // Without the preview, which would be in the way.
        arrow::target(
            editor.scene(),
            *draft.points.first()?,
            env.zoom,
            std::slice::from_ref(&draft.id),
        )
    }

    /// Ends the line being drawn; with a single point nothing is left.
    pub fn finish_draft(&mut self, editor: &mut Editor, env: Env) {
        let from = self.draft_start(editor, env);
        let Some(draft) = self.draft.take() else {
            return;
        };
        self.attach = None;
        if draft.points.len() < 2 {
            editor.cancel();
            return;
        }
        restart(editor);
        add_path(
            editor,
            env,
            self.tool,
            &draft.id,
            draft.seed,
            &draft.points,
            from,
        );
        // Bends placed by hand are kept.
        if draft.points.len() == 2 {
            route_free(editor, &draft.id);
        }
        editor.commit();
        self.drawn(draft.id);
    }
}
