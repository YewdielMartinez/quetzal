//! What the properties panel shows for the selection or the tool, and what a choice in it does.

use eco_canvas::{
    Command, Editor, Element, ElementId, FillStyle, Head, Kind, Linear, Rect, Scene, StrokeStyle,
    StylePatch, Text, TextAlign, VerticalAlign,
};
use gpui::{Context, Window};

use super::interact::{Env, Interaction};
use super::look::{self, ArrowType, Look};
use super::tool::Tool;
use super::{arrow, fit, CanvasEvent, CanvasView};
use crate::settings::CanvasStroke;

/// A property: not there, different among the selected, or one value.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Shown<T> {
    #[default]
    Hidden,
    Mixed,
    One(T),
}

impl<T: PartialEq> Shown<T> {
    fn of(values: impl Iterator<Item = T>) -> Self {
        let mut out = Self::Hidden;
        for value in values {
            out = match out {
                Self::Hidden => Self::One(value),
                Self::One(first) if first == value => Self::One(first),
                _ => return Self::Mixed,
            };
        }
        out
    }

    pub fn visible(&self) -> bool {
        !matches!(self, Self::Hidden)
    }

    pub fn is(&self, value: &T) -> bool {
        matches!(self, Self::One(v) if v == value)
    }

    pub fn value(&self) -> Option<&T> {
        match self {
            Self::One(v) => Some(v),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Props {
    pub stroke: Shown<String>,
    pub background: Shown<String>,
    pub fill: Shown<FillStyle>,
    pub width: Shown<f64>,
    pub line: Shown<StrokeStyle>,
    pub sloppiness: Shown<CanvasStroke>,
    pub round: Shown<bool>,
    pub arrow: Shown<ArrowType>,
    pub start_head: Shown<Head>,
    pub end_head: Shown<Head>,
    /// 2, 5 or 8.
    pub family: Shown<u32>,
    pub size: Shown<f64>,
    pub align: Shown<TextAlign>,
    pub vertical: Shown<VerticalAlign>,
    pub opacity: Shown<f64>,
    /// Elements or whole groups selected; 0 when the panel is for the tool.
    pub units: usize,
    pub locked: bool,
    pub grouped: bool,
}

/// One thing picked in the panel.
#[derive(Debug, Clone, PartialEq)]
pub enum Choice {
    Stroke(String),
    Background(String),
    Fill(FillStyle),
    Width(u32),
    Line(StrokeStyle),
    Round(bool),
    Arrow(ArrowType),
    StartHead(Head),
    EndHead(Head),
    Family(u32),
    Size(u32),
    Align(TextAlign),
    Vertical(VerticalAlign),
    Opacity(u32),
}

impl Choice {
    fn remember(&self, look: &mut Look) {
        match self {
            Self::Stroke(c) => look.stroke.clone_from(c),
            Self::Background(c) => look.background.clone_from(c),
            Self::Fill(f) => look.fill = f.as_str().into(),
            Self::Width(w) => look.width = *w,
            Self::Line(l) => look.line = l.as_str().into(),
            Self::Round(r) => look.round = *r,
            Self::Arrow(a) => look.arrow = *a,
            Self::StartHead(h) => look.start_head = h.as_str().into(),
            Self::EndHead(h) => look.end_head = h.as_str().into(),
            Self::Family(f) => look.font_family = Some(*f),
            Self::Size(s) => look.font_size = *s,
            Self::Align(a) => look.align = Some(a.as_str().into()),
            Self::Vertical(_) => {}
            Self::Opacity(o) => look.opacity = *o,
        }
    }

    fn patch(&self) -> StylePatch {
        let mut p = StylePatch::default();
        match self {
            Self::Stroke(c) => p.stroke_color = Some(c.clone()),
            Self::Background(c) => p.background_color = Some(c.clone()),
            Self::Fill(f) => p.fill_style = Some(*f),
            Self::Width(w) => p.stroke_width = Some(f64::from(*w)),
            Self::Line(l) => p.stroke_style = Some(*l),
            Self::Round(r) => p.roundness = Some(*r),
            Self::Arrow(a) => {
                p.roundness = Some(*a == ArrowType::Curved);
                p.elbowed = Some(*a == ArrowType::Elbow);
            }
            Self::StartHead(h) => p.start_head = Some(*h),
            Self::EndHead(h) => p.end_head = Some(*h),
            Self::Family(f) => p.font_family = Some(*f),
            Self::Size(s) => p.font_size = Some(f64::from(*s)),
            Self::Align(a) => p.text_align = Some(*a),
            Self::Vertical(v) => p.vertical_align = Some(*v),
            Self::Opacity(o) => p.opacity = Some(f64::from(*o)),
        }
        p
    }

    /// The selected elements the choice is for.
    fn applies(&self, kind: &Kind) -> bool {
        match self {
            Self::Round(_) => matches!(kind, Kind::Rectangle | Kind::Diamond | Kind::Line(_)),
            Self::Arrow(_) | Self::StartHead(_) | Self::EndHead(_) => {
                matches!(kind, Kind::Arrow(_))
            }
            Self::Background(_) | Self::Fill(_) => !matches!(kind, Kind::Arrow(_)),
            _ => true,
        }
    }
}

/// What the tool would draw, to read its properties from.
fn sample(tool: Tool, look: &Look, pen: CanvasStroke) -> Option<Element> {
    let line = vec![[0.0, 0.0], [1.0, 1.0]];
    let kind = match tool {
        Tool::Rectangle => Kind::Rectangle,
        Tool::Diamond => Kind::Diamond,
        Tool::Ellipse => Kind::Ellipse,
        Tool::Arrow => Kind::Arrow(Linear::arrow(line)),
        Tool::Line => Kind::Line(Linear::line(line)),
        Tool::Pencil => Kind::Freedraw(eco_canvas::Stroke {
            points: line.into(),
            pressures: Vec::new().into(),
            simulate_pressure: true,
        }),
        Tool::Text => Kind::Text(Text {
            font_family: pen.font_family(),
            ..Text::new("")
        }),
        Tool::Select | Tool::Hand | Tool::Eraser => return None,
    };
    let mut element = Element::new("sample".into(), kind, Rect::default());
    element.style.roughness = pen.roughness();
    look::dress(&mut element, look);
    Some(element)
}

fn family(family: u32) -> u32 {
    match family {
        1 | 5 => 5,
        3 | 8 => 8,
        _ => 2,
    }
}

fn gather(elements: &[&Element], scene: Option<&Scene>) -> Props {
    let each = || elements.iter().copied();
    let shape = |e: &&Element| {
        matches!(
            e.kind,
            Kind::Rectangle | Kind::Diamond | Kind::Ellipse | Kind::Line(_) | Kind::Arrow(_)
        )
    };
    let drawn = |e: &&Element| shape(e) || matches!(e.kind, Kind::Freedraw(_));
    let filled = |e: &&Element| drawn(e) && !matches!(e.kind, Kind::Arrow(_));
    let texts = || {
        each().filter_map(|e| match &e.kind {
            Kind::Text(t) => Some(t),
            _ => None,
        })
    };
    let arrows = || {
        each().filter_map(|e| match &e.kind {
            Kind::Arrow(l) => Some(l),
            _ => None,
        })
    };
    let has_background = each().filter(filled).any(|e| e.style.is_filled());
    Props {
        stroke: Shown::of(
            each()
                .filter(|e| drawn(e) || matches!(e.kind, Kind::Text(_)))
                .map(|e| e.style.stroke_color.clone()),
        ),
        background: Shown::of(
            each()
                .filter(filled)
                .map(|e| e.style.background_color.clone()),
        ),
        fill: if has_background {
            Shown::of(each().filter(filled).map(|e| e.style.fill_style))
        } else {
            Shown::Hidden
        },
        width: Shown::of(each().filter(drawn).map(|e| e.style.stroke_width)),
        line: Shown::of(each().filter(shape).map(|e| e.style.stroke_style)),
        sloppiness: Shown::of(each().filter(shape).map(|e| {
            if e.style.roughness == 0.0 {
                CanvasStroke::Clean
            } else {
                CanvasStroke::Hand
            }
        })),
        round: Shown::of(
            each()
                .filter(|e| matches!(e.kind, Kind::Rectangle | Kind::Diamond | Kind::Line(_)))
                .map(|e| e.style.roundness.is_some()),
        ),
        arrow: Shown::of(each().filter_map(ArrowType::of)),
        start_head: Shown::of(arrows().map(|l| l.start_head)),
        end_head: Shown::of(arrows().map(|l| l.end_head)),
        family: Shown::of(texts().map(|t| family(t.font_family))),
        size: Shown::of(texts().map(|t| t.font_size)),
        align: Shown::of(texts().map(|t| t.align)),
        vertical: Shown::of(
            texts()
                .filter(|t| {
                    t.container.as_ref().is_some_and(|c| {
                        scene.and_then(|s| s.get(c)).is_some_and(|c| {
                            matches!(c.kind, Kind::Rectangle | Kind::Diamond | Kind::Ellipse)
                        })
                    })
                })
                .map(|t| t.vertical),
        ),
        opacity: Shown::of(each().map(|e| e.style.opacity)),
        ..Props::default()
    }
}

/// The panel for this selection, or else for this tool; `None` shows no panel.
pub fn read(
    scene: &Scene,
    selection: &[ElementId],
    tool: Tool,
    look: &Look,
    pen: CanvasStroke,
) -> Option<Props> {
    let chosen: Vec<&Element> = selection
        .iter()
        .filter_map(|id| scene.get(id))
        .map(|e| &**e)
        .collect();
    if chosen.is_empty() {
        let sample = sample(tool, look, pen)?;
        return Some(gather(&[&sample], None));
    }
    if tool != Tool::Select {
        return None;
    }
    let mut all = chosen.clone();
    all.extend(
        chosen
            .iter()
            .filter_map(|e| fit_text(scene, e))
            .filter(|t| !selection.contains(&t.id)),
    );
    let mut units: Vec<&str> = chosen
        .iter()
        .map(|e| e.groups.last().map_or(e.id.as_str(), String::as_str))
        .collect();
    units.sort_unstable();
    units.dedup();
    Some(Props {
        units: units.len(),
        locked: chosen.iter().all(|e| e.locked),
        grouped: chosen.iter().any(|e| !e.groups.is_empty()),
        ..gather(&all, Some(scene))
    })
}

/// The text written in an element.
fn fit_text<'a>(scene: &'a Scene, shape: &Element) -> Option<&'a Element> {
    shape
        .bound
        .iter()
        .filter(|b| b.kind == eco_canvas::BoundKind::Text)
        .find_map(|b| scene.get(&b.id))
        .map(|e| &**e)
}

impl Interaction {
    /// Puts a choice on the selection; part of the step in progress.
    pub(super) fn put_choice(&mut self, editor: &mut Editor, env: Env, choice: &Choice) {
        let ids: Vec<ElementId> = self
            .selection
            .iter()
            .filter(|id| {
                editor
                    .scene()
                    .get(id)
                    .is_some_and(|e| choice.applies(&e.kind))
            })
            .cloned()
            .collect();
        if ids.is_empty() {
            return;
        }
        // A new kind of arrow that nothing routes: bend or straighten it here.
        if let Choice::Arrow(kind) = choice {
            for id in &ids {
                reshape(editor, id, *kind);
            }
        }
        let _ = editor.apply(Command::Style {
            ids: ids.clone(),
            patch: choice.patch(),
        });
        fit::refit(editor, &ids, env.measure);
    }
}

fn reshape(editor: &mut Editor, id: &ElementId, kind: ArrowType) {
    let Some(element) = editor.scene().get(id).cloned() else {
        return;
    };
    let Kind::Arrow(line) = &element.kind else {
        return;
    };
    if (kind == ArrowType::Elbow) == line.elbowed {
        return;
    }
    let (Some(&first), Some(&last)) = (line.points.first(), line.points.last()) else {
        return;
    };
    let points = if kind == ArrowType::Elbow {
        arrow::orthogonal(first, last)
    } else {
        vec![first, last]
    };
    let _ = editor.apply(Command::SetPoints {
        id: id.clone(),
        points,
    });
}

impl CanvasView {
    /// What the panel shows now.
    pub fn properties(&self) -> Option<Props> {
        if self.writing.is_some() {
            return None;
        }
        let scene = self.editor()?.scene();
        read(
            scene,
            self.ui.selection(),
            self.ui.tool(),
            &self.prefs.look,
            self.pen,
        )
    }

    /// Changes the selection, if any, and what is drawn next. While the pointer is held on the
    /// panel (opacity, picker) every change belongs to one undo step.
    pub fn choose(&mut self, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.prefs.clone();
        choice.remember(&mut self.prefs.look);
        if self.prefs != before {
            cx.emit(CanvasEvent::Prefs(self.prefs.clone()));
        }
        if self.ui.selection().is_empty() {
            cx.notify();
            return;
        }
        if self.holding {
            let started = self.adjusting;
            self.adjusting = true;
            self.act(window, cx, |ui, editor, env| {
                if started {
                    editor.cancel();
                }
                editor.begin();
                ui.put_choice(editor, env, &choice);
            });
        } else {
            self.settle(cx);
            self.act(window, cx, |ui, editor, env| {
                editor.begin();
                ui.put_choice(editor, env, &choice);
                editor.commit();
            });
        }
    }

    /// The pointer that was held on the panel is up.
    pub(super) fn let_go(&mut self, cx: &mut Context<Self>) {
        self.holding = false;
        if self.adjusting {
            self.adjusting = false;
            self.change(cx, |_, editor| editor.commit());
        }
    }
}
