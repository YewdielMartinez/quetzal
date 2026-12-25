//! The settings screen's state, and what changing a preference does to the running app.

use std::time::Duration;

use gpui::{
    AppContext as _, Context, Entity, PathPromptOptions, ScrollHandle, Subscription, Window,
};
use mk_theme::fonts;
use mk_ui::motion::{set_motion_preference, MotionPreference};
use mk_ui::{Select, SelectEvent, SelectOption, TextField, TextFieldEvent};

use super::QuetzalApp;
use crate::settings::{daily_name, folder_name, Motion, Settings, View};

/// The sections of the settings screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Section {
    #[default]
    Appearance,
    Editor,
    Vault,
    Graph,
    Ecosystem,
    Agents,
    Shortcuts,
    About,
}

impl Section {
    pub const ALL: [Section; 8] = [
        Self::Appearance,
        Self::Editor,
        Self::Vault,
        Self::Graph,
        Self::Ecosystem,
        Self::Agents,
        Self::Shortcuts,
        Self::About,
    ];

    /// The name `--open-settings=<name>` takes.
    pub fn slug(self) -> &'static str {
        match self {
            Self::Appearance => "appearance",
            Self::Editor => "editor",
            Self::Vault => "vault",
            Self::Graph => "graph",
            Self::Ecosystem => "ecosystem",
            Self::Agents => "agents",
            Self::Shortcuts => "shortcuts",
            Self::About => "about",
        }
    }

    pub fn parse(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.slug() == slug)
    }
}

/// What has to happen besides saving.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Save,
    Theme,
    /// The editors are built with their font, so they are built again.
    Editors,
    Motion,
    /// The icon set of every window changes at once.
    Icons,
    View,
    /// The file tree shows other rows.
    Tree,
    Mounts,
}

pub const FONTS: [&str; 6] = [
    fonts::MONO_FAMILY,
    "Cascadia Code",
    "Cascadia Mono",
    "Consolas",
    "Courier New",
    fonts::UI_FAMILY,
];

/// The controls of the open screen that keep their own state.
pub struct SettingsView {
    pub section: Section,
    pub scroll: ScrollHandle,
    pub font: Entity<Select>,
    pub folder: Entity<TextField>,
    pub daily: Entity<TextField>,
    /// The diary's folder.
    pub journal: Entity<TextField>,
    pub journal_invalid: bool,
    pub folder_invalid: bool,
    pub daily_invalid: bool,
    _subscriptions: Vec<Subscription>,
}

/// Pause before a continuously changing control (a slider, a text field) is written.
const SAVE_DELAY: Duration = Duration::from_millis(300);

pub fn motion_preference(motion: Motion) -> MotionPreference {
    match motion {
        Motion::System => MotionPreference::System,
        Motion::On => MotionPreference::Full,
        Motion::Reduced => MotionPreference::Reduce,
    }
}

/// Today's local `(year, month, day)`.
#[cfg(windows)]
pub(crate) fn today() -> (u16, u16, u16) {
    #[repr(C)]
    #[derive(Default)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        time: [u16; 4],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(time: *mut SystemTime);
    }
    let mut now = SystemTime::default();
    // SAFETY: GetLocalTime only writes one SYSTEMTIME, which `now` has the layout of.
    unsafe { GetLocalTime(&mut now) };
    (now.year, now.month, now.day)
}

/// Quetzal is a Windows app; elsewhere the date is UTC.
#[cfg(not(windows))]
pub(crate) fn today() -> (u16, u16, u16) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (
        year as u16,
        month as u16,
        (doy - (153 * mp + 2) / 5 + 1) as u16,
    )
}

impl QuetzalApp {
    pub fn open_settings(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        self.palette = None;
        self.dialog = None;
        if let Some(view) = &mut self.settings_view {
            view.section = section;
        } else {
            self.save_active(cx);
            self.settings_view = Some(self.settings_controls(section, cx));
        }
        window.focus(&self.focus);
        cx.notify();
    }

    pub fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings_view.take().is_some() {
            self.persist();
            self.focus_editor(window, cx);
            cx.notify();
        }
    }

    pub fn show_section(&mut self, section: Section, cx: &mut Context<Self>) {
        if let Some(view) = &mut self.settings_view {
            view.section = section;
            view.scroll.set_offset(gpui::Point::default());
            cx.notify();
        }
    }

    fn settings_controls(&mut self, section: Section, cx: &mut Context<Self>) -> SettingsView {
        let theme = self.theme;
        let saved = &self.settings.editor.font;
        let chosen = fonts::resolve(saved, fonts::MONO_FAMILY);
        let font = cx.new(|cx| {
            Select::new("settings-font", theme, cx)
                .options(
                    FONTS
                        .iter()
                        .filter(|f| fonts::is_available(f))
                        .map(|f| SelectOption::new(*f, *f)),
                )
                .with_value(chosen)
                .width(200.0)
        });
        let folder = self.new_field("Junto a la nota abierta", cx);
        let daily = self.new_field(crate::settings::DAILY_FORMAT, cx);
        let journal = self.new_field(crate::settings::JOURNAL_FOLDER, cx);
        journal.update(cx, |f, cx| f.set_text(&self.settings.journal_folder, cx));
        folder.update(cx, |f, cx| f.set_text(&self.settings.new_note_folder, cx));
        daily.update(cx, |f, cx| f.set_text(&self.settings.daily_format, cx));
        let subscriptions = vec![
            cx.subscribe(&font, |app, select, event, cx| {
                let SelectEvent::Changed(_) = event;
                if let Some(value) = select.read(cx).value() {
                    app.settings.editor.font = value.to_string();
                    app.retheme_editors(cx);
                    app.persist();
                    cx.notify();
                }
            }),
            cx.subscribe(&folder, |app, field, event, cx| {
                if matches!(event, TextFieldEvent::Changed) {
                    let name = folder_name(field.read(cx).text());
                    if let Some(view) = &mut app.settings_view {
                        view.folder_invalid = name.is_none();
                    }
                    if let Some(name) = name {
                        app.settings.new_note_folder = name;
                        app.persist_soon(cx);
                    }
                    cx.notify();
                }
            }),
            cx.subscribe(&daily, |app, field, event, cx| {
                if matches!(event, TextFieldEvent::Changed) {
                    let text = field.read(cx).text().to_string();
                    let valid = daily_name(&text, today()).is_some();
                    if let Some(view) = &mut app.settings_view {
                        view.daily_invalid = !valid;
                    }
                    if valid {
                        app.settings.daily_format = text;
                        app.persist_soon(cx);
                    }
                    cx.notify();
                }
            }),
            cx.subscribe(&journal, |app, field, event, cx| {
                if matches!(event, TextFieldEvent::Changed) {
                    // Empty is allowed while typing; a restart goes back to "Diario".
                    let name = folder_name(field.read(cx).text()).filter(|n| !n.is_empty());
                    if let Some(view) = &mut app.settings_view {
                        view.journal_invalid = name.is_none();
                    }
                    if let Some(name) = name {
                        app.settings.journal_folder = name;
                        app.persist_soon(cx);
                    }
                    cx.notify();
                }
            }),
        ];
        SettingsView {
            section,
            scroll: ScrollHandle::new(),
            font,
            folder,
            daily,
            journal,
            journal_invalid: false,
            folder_invalid: false,
            daily_invalid: false,
            _subscriptions: subscriptions,
        }
    }

    /// Changes a preference, applies it at once and saves it.
    pub fn change_settings(
        &mut self,
        effect: Effect,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Settings),
    ) {
        let before = self.settings.clone();
        change(&mut self.settings);
        if self.settings == before {
            return;
        }
        match effect {
            Effect::Save => {}
            Effect::Theme => self.apply_theme(window, cx),
            Effect::Editors => self.rebuild_editors(cx),
            Effect::Motion => set_motion_preference(motion_preference(self.settings.motion)),
            Effect::Icons => crate::icons::apply_style(self.settings.icon_style, cx),
            Effect::View => self.set_view(self.settings.editor.default_view, cx),
            Effect::Tree => self.rows = self.visible_rows(),
            Effect::Mounts => {
                // Saves before reopening.
                self.remount(cx);
                return;
            }
        }
        self.persist_soon(cx);
        cx.notify();
    }

    /// Replacing the task restarts the pause; `persist` on close covers a pending one.
    pub fn persist_soon(&mut self, cx: &mut Context<Self>) {
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            let _ = this.update(cx, |app, cx| {
                app.persist();
                cx.notify();
            });
        }));
    }

    pub fn set_view(&mut self, view: View, cx: &mut Context<Self>) {
        self.view = view;
        self.selection.clear();
        self.refresh_preview(cx);
        cx.notify();
    }

    /// Asks for the vault folder and reopens the index on it.
    pub fn pick_vault(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Usar como bóveda".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                // Unsaved text stays with the vault it belongs to.
                if !app.flush_all(cx) {
                    return;
                }
                app.vault_dir = path.clone();
                app.settings.vault = Some(path);
                app.remount(cx);
            });
        })
        .detach();
    }
}
