//! What shows of a card over its rectangle (the icon of its kind, the title of its target as it is
//! now and, for a task, its status), and the small mark of an element with a link. Display only:
//! the file is not touched.

use eco_canvas::{Element, Kind, Scene};
use gpui::{point, px, size, Bounds, Hsla, ShapedLine, Window};
use quetzal_vault::{Card, CardKind};

use super::paint::{Frame, Item, View};
use super::{link, text};
use crate::icons::{self, AppIcon};

/// Under this on screen a title is a bar.
const BAR_PX: f32 = 6.0;
const PAD: f32 = 12.0;
const ICON: f32 = 16.0;
const TITLE: f32 = 15.0;
const STATUS: f32 = 12.0;
/// The mark of a link, in screen pixels.
const MARK: f32 = 16.0;
/// Elements smaller than this on screen carry no mark: it would cover them.
const MARKED_MIN: f64 = 28.0;
/// The status beside the mark: its text, and how wide a shape must be on screen to carry it.
const STATUS_CHIP: f32 = 10.5;
const STATUS_MIN: f32 = 70.0;

fn icon_of(kind: CardKind) -> AppIcon {
    match kind {
        CardKind::Note => AppIcon::Note,
        CardKind::Task => AppIcon::Task,
        CardKind::Plan => AppIcon::Plan,
        CardKind::Document => AppIcon::Document,
        CardKind::Board => AppIcon::Canvas,
        CardKind::Table => AppIcon::LinkDronte,
        CardKind::Chat => AppIcon::LinkSelachi,
        CardKind::File => AppIcon::Attachment,
    }
}

/// The kind the card was made for, to draw a missing one.
fn made_for(element: &Element) -> CardKind {
    let kind = element
        .custom_data()
        .and_then(|d| d["quetzal"]["kind"].as_str());
    match kind {
        Some("task") => CardKind::Task,
        Some("plan") => CardKind::Plan,
        Some("document") => CardKind::Document,
        Some("board") => CardKind::Board,
        Some("table") => CardKind::Table,
        Some("chat") => CardKind::Chat,
        _ => CardKind::Note,
    }
}

/// What the bound text says, shown until the target is read.
fn written(element: &Element, scene: &Scene) -> String {
    element
        .bound
        .iter()
        .find_map(|b| match &scene.get(&b.id)?.kind {
            Kind::Text(t) => Some(t.original.replace(['\n', '\r'], " ")),
            _ => None,
        })
        .unwrap_or_default()
}

/// One line of at most `width` pixels, cut with an ellipsis.
fn fitted(
    view: &View,
    line: &str,
    font_px: f32,
    width: f32,
    color: Hsla,
    window: &Window,
) -> ShapedLine {
    let shape = |line: String| {
        let font = text::face(view.theme, 2);
        text::shape(window, line, font, font_px, color)
    };
    let line: String = line.chars().filter(|c| !c.is_control()).take(300).collect();
    let mut shaped = shape(line.clone());
    let mut keep = line.chars().count();
    while f32::from(shaped.width) > width && keep > 0 {
        let share = width / f32::from(shaped.width).max(1.0);
        keep = ((keep as f32 * share) as usize).min(keep - 1);
        let cut: String = line.chars().take(keep).collect();
        shaped = shape(format!("{}…", cut.trim_end()));
    }
    shaped
}

fn glyph(frame: &mut Frame, icon: AppIcon, at: [f32; 2], side: f32, color: Hsla) {
    frame.items.push(Item::Icon {
        path: icons::path(icon),
        bounds: Bounds::new(point(px(at[0]), px(at[1])), size(px(side), px(side))),
        color,
    });
}

/// The face of a card; `found` is `None` until the index has answered.
pub fn face(
    view: &View,
    element: &Element,
    scene: &Scene,
    found: Option<&Card>,
    window: &Window,
    frame: &mut Frame,
) {
    let zoom = view.camera.zoom as f32;
    let b = element.local_bounds();
    let [x, y] = view.at([b.x, b.y]);
    let (w, h) = (b.w as f32 * zoom, b.h as f32 * zoom);
    let title_px = text::quantize(TITLE * zoom);
    if !title_px.is_finite() || title_px < 2.0 {
        return;
    }
    let ink = view
        .palette
        .resolve("#1e1e1e", element.style.opacity)
        .unwrap_or(view.palette.muted);
    let muted = view.palette.muted;
    let (kind, title, status, missing) = match found {
        Some(Card::Found(info)) => (info.kind, info.title.clone(), info.status.clone(), false),
        Some(Card::Missing) => (made_for(element), written(element, scene), None, true),
        None => (made_for(element), written(element, scene), None, false),
    };
    if title_px < BAR_PX {
        frame.items.push(Item::Quad(
            Bounds::new(
                point(px(x + PAD * zoom), px(y + h / 2.0 - 0.5)),
                size(px((w - PAD * 2.0 * zoom).max(0.0)), px(1.0)),
            ),
            ink.alpha(ink.a * 0.5),
        ));
        return;
    }
    let second = if missing {
        Some(("No encontrado".to_string(), view.theme.colors.error.into()))
    } else {
        status.map(|s| (s, muted))
    };
    let status_px = text::quantize(STATUS * zoom);
    let (title_h, status_h) = (title_px * 1.3, status_px * 1.35);
    let block = title_h + second.as_ref().map_or(0.0, |_| status_h);
    let top = y + (h - block) / 2.0;
    let icon = ICON * zoom;
    let text_x = x + PAD * zoom + icon + 8.0 * zoom;
    let room = (x + w - PAD * zoom - text_x).max(0.0);
    glyph(
        frame,
        icon_of(kind),
        [x + PAD * zoom, top + (title_h - icon) / 2.0],
        icon,
        muted,
    );
    let color = if missing { muted } else { ink };
    frame.items.push(Item::Line {
        line: fitted(view, &title, title_px, room, color, window),
        origin: point(px(text_x), px(top)),
        height: px(title_h),
    });
    if let Some((words, color)) = second.filter(|_| status_px >= BAR_PX) {
        frame.items.push(Item::Line {
            line: fitted(view, &words, status_px, room, color, window),
            origin: point(px(text_x), px(top + title_h)),
            height: px(status_h),
        });
    }
}

/// The status of the task an element is tied to, or that it is gone; nothing for other links.
fn task_status(element: &Element, found: Option<&Card>) -> Option<(String, bool)> {
    match found? {
        Card::Found(info) if info.kind == CardKind::Task => Some((info.status.clone()?, false)),
        Card::Missing if link::of(element)?.starts_with("quetzal://task/") => {
            Some(("No encontrada".into(), true))
        }
        _ => None,
    }
}

/// A small chip on the top right corner of an element that leads somewhere, and beside it the
/// status of its task.
pub fn mark(
    view: &View,
    element: &Element,
    found: Option<&Card>,
    window: &Window,
    frame: &mut Frame,
) {
    if link::of(element).is_none() {
        return;
    }
    let b = element.aabb();
    if b.w.max(b.h) * view.camera.zoom < MARKED_MIN {
        return;
    }
    let [x, y] = view.at([b.x + b.w, b.y]);
    let at = [x - MARK / 2.0, y - MARK / 2.0];
    let chip = |frame: &mut Frame, at: [f32; 2], width: f32| {
        frame.items.push(Item::Box {
            bounds: Bounds::new(point(px(at[0]), px(at[1])), size(px(width), px(MARK))),
            fill: view.theme.colors.surface_2.into(),
            border: view.theme.colors.surface_4.into(),
            radius: px(MARK / 2.0),
        });
    };
    chip(frame, at, MARK);
    glyph(
        frame,
        AppIcon::LinkShape,
        [at[0] + 2.0, at[1] + 2.0],
        MARK - 4.0,
        view.theme.colors.accent.into(),
    );
    // Only where it does not crowd the shape.
    let width = (b.w * view.camera.zoom) as f32;
    let Some((words, gone)) = task_status(element, found).filter(|_| width >= STATUS_MIN) else {
        return;
    };
    // The chip is of the theme, so its words are too.
    let c = view.theme.colors;
    let color = if gone { c.error } else { c.muted }.into();
    let line = fitted(view, &words, STATUS_CHIP, width - MARK - 8.0, color, window);
    let pill = f32::from(line.width) + 12.0;
    let left = at[0] - pill - 3.0;
    chip(frame, [left, at[1]], pill);
    frame.items.push(Item::Line {
        line,
        origin: point(px(left + 6.0), px(at[1])),
        height: px(MARK),
    });
}
