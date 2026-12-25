//! How the window is framed: floating panels over one frame, or one background and hairlines.

use gpui::{div, prelude::*, px, Div, Rgba};
use mk_theme::{Mode, Theme};

use crate::settings::FrameStyle;

/// The space between panels and around them.
pub const GUTTER: f32 = 8.0;
const RADIUS: f32 = 14.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Chrome {
    /// The plane behind the title bar and the sidebar.
    pub frame: Rgba,
    /// The content and the inspector.
    pub panel: Rgba,
    /// Outline of a panel, where its tone alone does not set it apart.
    pub outline: Option<Rgba>,
    /// Hairlines between the zones of the flat style; `None` means floating panels.
    pub line: Option<Rgba>,
}

pub fn chrome(theme: &Theme, style: FrameStyle) -> Chrome {
    let c = theme.colors;
    let (frame, panel, outline) = match theme.mode {
        Mode::Light => (c.surface_2, c.surface_0, None),
        Mode::Dark => (c.surface_0, c.bg, None),
        // OLED stays black: the outline draws the panel.
        Mode::Oled => (c.bg, c.bg, Some(c.outline_soft)),
    };
    match style {
        FrameStyle::Panels => Chrome {
            frame,
            panel,
            outline,
            line: None,
        },
        FrameStyle::Flat => Chrome {
            frame: panel,
            panel,
            outline: None,
            line: Some(c.outline_soft),
        },
    }
}

impl Chrome {
    pub fn floating(&self) -> bool {
        self.line.is_none()
    }

    /// The box of the content or the inspector. Its children paint no background of their own,
    /// so the rounded corners stay.
    pub fn panel_box(&self) -> Div {
        div()
            .h_full()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(self.panel)
            .when(self.floating(), |d| d.rounded(px(RADIUS)))
            .when_some(self.outline, |d, color| d.border_1().border_color(color))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panels_stand_out_and_flat_is_one_background() {
        for mode in [Mode::Dark, Mode::Light, Mode::Oled] {
            let theme = Theme::for_mode(mode);
            let panels = chrome(&theme, FrameStyle::Panels);
            assert!(panels.floating());
            assert!(
                panels.frame != panels.panel || panels.outline.is_some(),
                "{mode:?}"
            );
            let flat = chrome(&theme, FrameStyle::Flat);
            assert_eq!(flat.frame, flat.panel);
            assert!(flat.line.is_some() && !flat.floating());
        }
    }
}
