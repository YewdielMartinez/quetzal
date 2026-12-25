//! Neutral controls for the task views: the accent is left for the one main action, so colour
//! only says priority, status or lateness.

use eco_tasks::{Board, Tone};
use gpui::Rgba;
use mk_theme::Theme;

use super::tone_color;
use crate::tasks::grouping;

/// The theme with a grey accent, for selectors, menus, checkboxes and quiet buttons.
pub(in crate::ui) fn neutral(theme: Theme) -> Theme {
    let muted = theme.colors.muted;
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    theme.with_accent((byte(muted.r) << 16) | (byte(muted.g) << 8) | byte(muted.b))
}

/// The theme whose filled chips say something with `color`.
pub(super) fn tinted(theme: Theme, color: Rgba) -> Theme {
    let mut theme = neutral(theme);
    theme.colors.surface_3 = Rgba { a: 0.18, ..color };
    theme.colors.text = color;
    theme
}

/// The colour of a status, if it has one of its own.
pub(super) fn status_color(theme: &Theme, board: &Board, status: &str) -> Option<Rgba> {
    let tone = grouping::status_tone(board, status);
    (tone != Tone::Neutral).then(|| tone_color(theme, tone))
}
