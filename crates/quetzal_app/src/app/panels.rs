//! The two side panels: the vault (left) and the information (right). One toggle serves the
//! shortcut, the title bar and the palette; focus mode hides both and brings them back.

use gpui::{Context, Window};

use super::QuetzalApp;

/// Narrower than this, the vault panel does not fit beside the note.
pub const SIDEBAR_MIN_W: f32 = 640.0;
/// Narrower than this, the information panel does not fit beside the note.
pub const INSPECTOR_MIN_W: f32 = 900.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Sidebar,
    Inspector,
}

/// Why a panel cannot show now, or `None` when it can. The reason is the tooltip of its button.
pub fn blocked(
    panel: Panel,
    width: f32,
    graph_open: bool,
    settings_open: bool,
) -> Option<&'static str> {
    if settings_open {
        return Some("Cierra la configuración para cambiar los paneles");
    }
    match panel {
        Panel::Sidebar if width < SIDEBAR_MIN_W => {
            Some("La ventana es demasiado estrecha para mostrar la bóveda")
        }
        Panel::Inspector if graph_open => {
            Some("El grafo, las tareas, los planes y las pizarras no muestran la información")
        }
        Panel::Inspector if width < INSPECTOR_MIN_W => {
            Some("La ventana es demasiado estrecha para mostrar la información")
        }
        _ => None,
    }
}

/// Flips one panel's switch and leaves the other as it is.
pub fn flip(panel: Panel, sidebar: &mut bool, inspector: &mut bool) {
    let open = match panel {
        Panel::Sidebar => sidebar,
        Panel::Inspector => inspector,
    };
    *open = !*open;
}

/// Focus mode: hides both panels, or, when it is already on, brings back the switches saved
/// when it started.
pub fn focus_mode(sidebar: &mut bool, inspector: &mut bool, saved: &mut Option<(bool, bool)>) {
    match saved.take() {
        Some((s, i)) => {
            *sidebar = s;
            *inspector = i;
        }
        None => {
            *saved = Some((*sidebar, *inspector));
            *sidebar = false;
            *inspector = false;
        }
    }
}

/// The switches to remember: in focus mode, the ones from before it.
pub fn remembered(sidebar: bool, inspector: bool, saved: Option<(bool, bool)>) -> (bool, bool) {
    saved.unwrap_or((sidebar, inspector))
}

impl QuetzalApp {
    /// Shows or hides a panel. A panel that cannot show now explains why instead. A toggle ends
    /// focus mode: the panels are then what the user chose last.
    pub fn toggle_panel(&mut self, panel: Panel, window: &Window, cx: &mut Context<Self>) {
        let width = f32::from(window.viewport_size().width);
        if let Some(reason) = blocked(
            panel,
            width,
            self.graph_open || self.tasks.open || self.plans_open || self.canvas.open,
            self.settings_view.is_some(),
        ) {
            self.notify_user(reason, cx);
            return;
        }
        self.focus_saved = None;
        flip(panel, &mut self.sidebar_open, &mut self.inspector_open);
        self.persist();
        cx.notify();
    }

    /// Hides both panels, or restores them as they were before.
    pub fn toggle_focus_mode(&mut self, cx: &mut Context<Self>) {
        focus_mode(
            &mut self.sidebar_open,
            &mut self.inspector_open,
            &mut self.focus_saved,
        );
        self.persist();
        cx.notify();
    }

    /// Sets the panels to write: in focus mode, the ones from before it, so a restart brings
    /// them back. Called by `persist`.
    pub(super) fn store_panels(&mut self) {
        let (sidebar, inspector) =
            remembered(self.sidebar_open, self.inspector_open, self.focus_saved);
        self.settings.sidebar_open = sidebar;
        self.settings.inspector_open = inspector;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_panel_flips_alone() {
        for panel in [Panel::Sidebar, Panel::Inspector] {
            let (mut sidebar, mut inspector) = (true, false);
            flip(panel, &mut sidebar, &mut inspector);
            let expected = match panel {
                Panel::Sidebar => (false, false),
                Panel::Inspector => (true, true),
            };
            assert_eq!((sidebar, inspector), expected);
        }
    }

    #[test]
    fn focus_mode_restores_every_combination() {
        for sidebar in [true, false] {
            for inspector in [true, false] {
                let (mut s, mut i, mut saved) = (sidebar, inspector, None);
                focus_mode(&mut s, &mut i, &mut saved);
                assert_eq!((s, i), (false, false), "focus hides both");
                assert_eq!(remembered(s, i, saved), (sidebar, inspector));
                focus_mode(&mut s, &mut i, &mut saved);
                assert_eq!((s, i), (sidebar, inspector), "focus again restores");
                assert_eq!(saved, None);
            }
        }
    }

    #[test]
    fn a_panel_toggle_during_focus_mode_keeps_what_it_shows() {
        let (mut s, mut i, mut saved) = (true, true, None);
        focus_mode(&mut s, &mut i, &mut saved);
        // What the app does on a toggle: the focus ends, then the panel flips.
        saved = None;
        flip(Panel::Inspector, &mut s, &mut i);
        assert_eq!((s, i), (false, true));
        assert_eq!(remembered(s, i, saved), (false, true));
    }

    #[test]
    fn panels_that_cannot_show_say_why() {
        assert!(blocked(Panel::Sidebar, 639.0, false, false).is_some());
        assert_eq!(blocked(Panel::Sidebar, 640.0, false, false), None);
        assert!(blocked(Panel::Inspector, 899.0, false, false).is_some());
        assert_eq!(blocked(Panel::Inspector, 900.0, false, false), None);
        assert!(blocked(Panel::Inspector, 1200.0, true, false).is_some());
        assert_eq!(blocked(Panel::Sidebar, 1200.0, true, false), None);
        assert!(blocked(Panel::Sidebar, 1200.0, false, true).is_some());
    }

    #[test]
    fn settings_keep_both_panels_and_default_to_shown() {
        let dir = tempfile::tempdir().unwrap();
        let (defaults, _) = crate::settings::load(dir.path());
        assert!(defaults.sidebar_open && defaults.inspector_open);

        let settings = crate::settings::Settings {
            sidebar_open: false,
            ..crate::settings::Settings::default()
        };
        crate::settings::save(dir.path(), &settings).unwrap();
        let (back, warning) = crate::settings::load(dir.path());
        assert_eq!(warning, None);
        assert!(!back.sidebar_open);
        assert!(back.inspector_open);
    }

    #[test]
    fn bad_or_missing_panel_values_fall_back_to_shown() {
        let dir = tempfile::tempdir().unwrap();
        let text = r#"{"sidebar_open":"no","inspector_open":null}"#;
        std::fs::write(dir.path().join(crate::settings::FILE), text).unwrap();
        let (settings, warning) = crate::settings::load(dir.path());
        assert_eq!(warning, None);
        assert!(settings.sidebar_open && settings.inspector_open);

        std::fs::write(
            dir.path().join(crate::settings::FILE),
            r#"{"inspector_open":false}"#,
        )
        .unwrap();
        let (settings, _) = crate::settings::load(dir.path());
        assert!(settings.sidebar_open);
        assert!(!settings.inspector_open);
    }
}
