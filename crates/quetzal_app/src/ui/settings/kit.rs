//! Pieces shared by the sections, laid out as Dronte's settings: cards of rows with the title and
//! description on the left and the control on the right.

use std::path::Path;
use std::rc::Rc;

use gpui::{
    div, prelude::*, px, AnyElement, App, Context, Div, FontWeight, IntoElement, SharedString,
    Window,
};
use mk_theme::{Radius, Theme};
use mk_ui::SettingRow;

use crate::app::{Effect, QuetzalApp};
use crate::settings::Settings;

/// What the sections need to build rows.
#[derive(Clone, Copy)]
pub struct Kit {
    pub theme: Theme,
    /// Narrow windows put the control under the text.
    pub stacked: bool,
}

impl Kit {
    pub fn row(
        &self,
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
        control: impl IntoElement,
    ) -> AnyElement {
        self.row_checked(title, description, None, control)
    }

    pub fn row_checked(
        &self,
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
        error: Option<&'static str>,
        control: impl IntoElement,
    ) -> AnyElement {
        let description = description.into();
        SettingRow::new(&self.theme, title, control)
            .description_opt((!description.is_empty()).then_some(description))
            .error(error.map(SharedString::from))
            .stacked(self.stacked)
            .into_any_element()
    }

    /// A titled card of rows.
    pub fn group(&self, title: &'static str, rows: Vec<AnyElement>) -> AnyElement {
        let c = self.theme.colors;
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(8.0))
            .when(!title.is_empty(), |d| {
                d.child(
                    div()
                        .px(px(4.0))
                        .text_size(px(self.theme.typography.ui_size_xs))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c.muted)
                        .child(title),
                )
            })
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .py(px(6.0))
                    .rounded(px(Radius::MD))
                    .bg(c.surface_1)
                    .children(rows),
            )
            .into_any_element()
    }

    /// A small muted value next to a control.
    pub fn value(&self, text: impl Into<SharedString>) -> Div {
        div()
            .flex_none()
            .whitespace_nowrap()
            .text_size(px(self.theme.typography.ui_size_sm))
            .text_color(self.theme.colors.muted)
            .child(text.into())
    }

    pub fn with_value(&self, control: impl IntoElement, unit: impl Into<SharedString>) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(control)
            .child(self.value(unit))
    }

    /// Monospace text that is cut rather than pushing the row.
    pub fn path(&self, text: String) -> Div {
        div()
            .max_w(px(320.0))
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .font_family(self.theme.typography.mono_family)
            .text_size(px(self.theme.typography.ui_size_sm))
            .text_color(self.theme.colors.muted)
            .child(text)
    }

    /// Read-only keys of a shortcut.
    pub fn keys(&self, keys: &[&'static str]) -> Div {
        let c = self.theme.colors;
        let ty = self.theme.typography;
        div().flex().gap(px(4.0)).children(keys.iter().map(|key| {
            div()
                .flex_none()
                .px(px(6.0))
                .py(px(1.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(c.outline_soft)
                .bg(c.surface_2)
                .font_family(ty.mono_family)
                .text_size(px(11.0))
                .line_height(px(15.0))
                .child(*key)
        }))
    }
}

/// A control callback that changes one preference.
pub fn pref<V: 'static>(
    cx: &Context<QuetzalApp>,
    effect: Effect,
    change: impl Fn(&mut Settings, V) + 'static,
) -> impl Fn(V, &mut Window, &mut App) + 'static {
    let app = cx.weak_entity();
    let change = Rc::new(change);
    move |value, window, cx| {
        let change = change.clone();
        // A failed update means the window is gone.
        let _ = app.update(cx, |app, cx| {
            app.change_settings(effect, window, cx, move |s| change(s, value));
        });
    }
}

/// `path` with the user's folder as `~`, so the name is not on screen.
pub fn abbreviate(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_is_hidden() {
        let home = Path::new("base").join("someone");
        let shown = abbreviate(&home.join("notes"), Some(&home));
        assert!(shown.starts_with('~') && shown.ends_with("notes") && !shown.contains("someone"));
        assert_eq!(abbreviate(&home, Some(&home)), "~");
        assert_eq!(abbreviate(Path::new("other"), Some(&home)), "other");
    }
}
