//! `<data-dir>/settings.json`.

use std::io;
use std::path::{Component, Path, PathBuf};

use quetzal_graph::LayoutConfig;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};

use crate::canvas::look::CanvasPrefs;
use crate::tasks::TaskPrefs;

pub const FILE: &str = "settings.json";

/// A folder the user mounted by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Folder {
    pub path: PathBuf,
    #[serde(default)]
    pub read_only: bool,
}

/// What the user chose for one project's documentation. A project without an entry is mounted
/// with `README.md`, `CLAUDE.md`, `AGENTS.md` and `docs/`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectDocsPref {
    /// The project folder.
    pub path: PathBuf,
    pub off: bool,
    /// More documentation folders, relative to the project.
    pub folders: Vec<String>,
}

/// The same project folder, as Windows compares paths.
pub fn same_folder(a: &Path, b: &Path) -> bool {
    let key = |p: &Path| {
        p.components()
            .collect::<PathBuf>()
            .to_string_lossy()
            .to_lowercase()
    };
    key(a) == key(b)
}

/// A value of the wrong shape (an option from a newer version, a typo) resets only its field.
fn lenient<'de, D, T>(de: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + DeserializeOwned,
{
    let value = serde_json::Value::deserialize(de)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// `lenient` for a switch that is on unless the file says otherwise: a bad value is on too.
fn lenient_on<'de, D>(de: D) -> Result<bool, D::Error>
where
    D: Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(de)?;
    Ok(serde_json::from_value(value).unwrap_or(true))
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    Compact,
    #[default]
    Normal,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Motion {
    /// Follows Windows' "Show animations".
    #[default]
    System,
    On,
    Reduced,
}

/// How the window is framed: floating rounded panels, or one background with hairlines.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FrameStyle {
    #[default]
    Panels,
    Flat,
}

/// Style of the UI icons: pixel art (default) or line icons. Maps to `mk_icons::IconSet`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IconStyle {
    #[default]
    Pixel,
    Stroke,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum View {
    #[default]
    Edit,
    Preview,
    Split,
}

/// The look of what is drawn on the boards: exact lines or unsteady ones.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CanvasStroke {
    #[default]
    Clean,
    Hand,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorPrefs {
    /// Empty means the embedded monospace font.
    #[serde(deserialize_with = "lenient")]
    pub font: String,
    pub font_size: u32,
    /// Line height as a percentage of the font size.
    pub line_spacing: u32,
    /// Widest readable column in px; 0 has no limit.
    pub max_width: u32,
    pub wrap: bool,
    pub line_numbers: bool,
    #[serde(deserialize_with = "lenient")]
    pub default_view: View,
    pub autosave_ms: u32,
    #[serde(deserialize_with = "lenient")]
    pub helps: Helps,
}

/// The automatic helps of the editor, each with its own switch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Helps {
    pub continue_lists: bool,
    pub auto_close: bool,
    pub paste_url: bool,
    pub format_bar: bool,
    pub slash_menu: bool,
    pub autocomplete: bool,
}

impl Default for Helps {
    fn default() -> Self {
        Self {
            continue_lists: true,
            auto_close: true,
            paste_url: true,
            format_bar: true,
            slash_menu: true,
            autocomplete: true,
        }
    }
}

pub const FONT_SIZE: (u32, u32) = (10, 24);
pub const LINE_SPACING: (u32, u32) = (120, 220);
pub const AUTOSAVE_MS: (u32, u32) = (200, 5000);
pub const LABEL_SIZE: (u32, u32) = (8, 24);
pub const REPULSION: (u32, u32) = (50, 800);
pub const LINK_DISTANCE: (u32, u32) = (30, 250);

impl Default for EditorPrefs {
    fn default() -> Self {
        Self {
            font: String::new(),
            font_size: 14,
            line_spacing: 155,
            max_width: 760,
            wrap: true,
            line_numbers: false,
            default_view: View::Edit,
            autosave_ms: 800,
            helps: Helps::default(),
        }
    }
}

impl EditorPrefs {
    pub fn line_px(&self) -> f32 {
        (self.font_size as f32 * self.line_spacing as f32 / 100.0).round()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphPrefs {
    pub tags: bool,
    pub attachments: bool,
    pub orphans: bool,
    /// Tasks, plans and project documents as nodes. Only plans start on: tasks and documents
    /// outnumber the notes.
    pub tasks: bool,
    pub plans: bool,
    pub documents: bool,
    /// Whiteboards as nodes.
    pub boards: bool,
    pub label_size: u32,
    pub repulsion: u32,
    pub link_distance: u32,
}

impl Default for GraphPrefs {
    fn default() -> Self {
        let layout = LayoutConfig::default();
        Self {
            tags: false,
            attachments: false,
            orphans: true,
            tasks: false,
            plans: true,
            documents: false,
            boards: true,
            label_size: 12,
            repulsion: -layout.charge as u32,
            link_distance: layout.link_distance as u32,
        }
    }
}

impl GraphPrefs {
    /// The physics the graph view hands to `quetzal_graph`.
    pub fn layout_config(&self) -> LayoutConfig {
        LayoutConfig {
            charge: -(self.repulsion as f32),
            link_distance: self.link_distance as f32,
            ..LayoutConfig::default()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EcosystemPrefs {
    pub bridge_selachi: bool,
    pub bridge_dronte: bool,
    pub highlight_memory: bool,
}

impl Default for EcosystemPrefs {
    fn default() -> Self {
        Self {
            bridge_selachi: true,
            bridge_dronte: true,
            highlight_memory: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// `None` means `Documents\Quetzal`. `--vault` wins for one run without being saved.
    pub vault: Option<PathBuf>,
    pub folders: Vec<Folder>,
    pub open_tabs: Vec<PathBuf>,
    pub active_tab: Option<PathBuf>,
    /// Collapsed groups and folders of the file tree (see `tree::Row::key`).
    pub collapsed: Vec<String>,
    /// The vault panel (left) is shown. Focus mode saves the state from before it here.
    #[serde(deserialize_with = "lenient_on")]
    pub sidebar_open: bool,
    /// The information panel (right) is shown.
    #[serde(deserialize_with = "lenient_on")]
    pub inspector_open: bool,
    /// `dark`, `light`, `oled`, anything else follows the system.
    #[serde(deserialize_with = "lenient")]
    pub theme: String,
    /// A motion-kit palette slug; empty is the default design.
    #[serde(deserialize_with = "lenient")]
    pub palette: String,
    /// `#RRGGBB`; empty keeps the accent of the theme.
    #[serde(deserialize_with = "lenient")]
    pub accent: String,
    #[serde(deserialize_with = "lenient")]
    pub density: Density,
    #[serde(deserialize_with = "lenient")]
    pub motion: Motion,
    /// `"pixel"` (default) or `"stroke"`: the set of UI icons.
    #[serde(deserialize_with = "lenient")]
    pub icon_style: IconStyle,
    #[serde(deserialize_with = "lenient")]
    pub frame: FrameStyle,
    /// Task files, boards and their attachments also show in the file tree.
    #[serde(deserialize_with = "lenient")]
    pub show_task_files: bool,
    #[serde(deserialize_with = "lenient")]
    pub editor: EditorPrefs,
    pub auto_mount_selachi: bool,
    pub auto_mount_dronte: bool,
    /// Folder of the vault for new notes, `/`-separated; empty follows the open note.
    #[serde(deserialize_with = "lenient")]
    pub new_note_folder: String,
    /// Name of the daily note with `YYYY`, `YY`, `MM` and `DD`.
    #[serde(deserialize_with = "lenient")]
    pub daily_format: String,
    #[serde(deserialize_with = "lenient")]
    pub graph: GraphPrefs,
    #[serde(deserialize_with = "lenient")]
    pub ecosystem: EcosystemPrefs,
    #[serde(deserialize_with = "lenient")]
    pub project_docs: Vec<ProjectDocsPref>,
    #[serde(deserialize_with = "lenient")]
    pub tasks: TaskPrefs,
    /// Limpio or A mano, as last chosen on a board.
    #[serde(deserialize_with = "lenient")]
    pub canvas_stroke: CanvasStroke,
    /// The style of new elements, the grid and the guides.
    #[serde(deserialize_with = "lenient")]
    pub canvas: CanvasPrefs,
    /// Export and copy boards with the colours of the dark screen.
    #[serde(deserialize_with = "lenient")]
    pub export_dark: bool,
    /// Folder of the vault for the diary, `/`-separated.
    #[serde(deserialize_with = "lenient")]
    pub journal_folder: String,
    /// Agents may write in the diary.
    #[serde(deserialize_with = "lenient_on")]
    pub journal_agents: bool,
    /// Open today's note when the app starts.
    #[serde(deserialize_with = "lenient")]
    pub open_today: bool,
}

pub const DAILY_FORMAT: &str = "YYYY-MM-DD";
pub const JOURNAL_FOLDER: &str = "Diario";

impl Default for Settings {
    fn default() -> Self {
        Self {
            vault: None,
            folders: Vec::new(),
            open_tabs: Vec::new(),
            active_tab: None,
            collapsed: Vec::new(),
            sidebar_open: true,
            inspector_open: true,
            theme: String::new(),
            palette: String::new(),
            accent: String::new(),
            density: Density::default(),
            motion: Motion::default(),
            icon_style: IconStyle::default(),
            frame: FrameStyle::default(),
            show_task_files: false,
            editor: EditorPrefs::default(),
            auto_mount_selachi: true,
            auto_mount_dronte: true,
            new_note_folder: String::new(),
            daily_format: DAILY_FORMAT.into(),
            graph: GraphPrefs::default(),
            ecosystem: EcosystemPrefs::default(),
            project_docs: Vec::new(),
            tasks: TaskPrefs::default(),
            canvas_stroke: CanvasStroke::default(),
            canvas: CanvasPrefs::default(),
            export_dark: false,
            journal_folder: JOURNAL_FOLDER.into(),
            journal_agents: true,
            open_today: false,
        }
    }
}

impl Settings {
    pub fn docs_on(&self, project: &Path) -> bool {
        !self
            .project_docs
            .iter()
            .any(|p| p.off && same_folder(&p.path, project))
    }

    pub fn set_docs_on(&mut self, project: &Path, on: bool) {
        match self
            .project_docs
            .iter_mut()
            .find(|p| same_folder(&p.path, project))
        {
            Some(pref) => pref.off = !on,
            None if !on => self.project_docs.push(ProjectDocsPref {
                path: project.to_path_buf(),
                off: true,
                folders: Vec::new(),
            }),
            None => {}
        }
        // Nothing left to remember.
        self.project_docs.retain(|p| p.off || !p.folders.is_empty());
    }

    /// Brings hand-edited numbers and names back into range.
    fn sanitize(&mut self) {
        let clamp = |v: &mut u32, (lo, hi): (u32, u32)| *v = (*v).clamp(lo, hi);
        clamp(&mut self.editor.font_size, FONT_SIZE);
        clamp(&mut self.editor.line_spacing, LINE_SPACING);
        clamp(&mut self.editor.autosave_ms, AUTOSAVE_MS);
        clamp(&mut self.graph.label_size, LABEL_SIZE);
        clamp(&mut self.graph.repulsion, REPULSION);
        clamp(&mut self.graph.link_distance, LINK_DISTANCE);
        self.new_note_folder = folder_name(&self.new_note_folder).unwrap_or_default();
        if daily_name(&self.daily_format, (2000, 1, 1)).is_none() {
            self.daily_format = DAILY_FORMAT.into();
        }
        self.journal_folder = folder_name(&self.journal_folder)
            .filter(|folder| !folder.is_empty())
            .unwrap_or_else(|| JOURNAL_FOLDER.into());
    }
}

/// A folder inside the vault: relative, without `..`. `None` when it is not.
pub fn folder_name(text: &str) -> Option<String> {
    let text = text.trim().replace('\\', "/");
    let text = text.trim_end_matches('/');
    let inside = Path::new(text)
        .components()
        .all(|c| matches!(c, Component::Normal(_)));
    (inside && !text.contains(':')).then(|| text.to_string())
}

/// The daily note's name for a `(year, month, day)`. `None` when the format gives no file name.
pub fn daily_name(format: &str, (year, month, day): (u16, u16, u16)) -> Option<String> {
    let name = format
        .trim()
        .replace("YYYY", &format!("{year:04}"))
        .replace("YY", &format!("{:02}", year % 100))
        .replace("MM", &format!("{month:02}"))
        .replace("DD", &format!("{day:02}"));
    let bad = |c: char| "<>:\"|?*".contains(c) || c.is_control();
    if name.contains(bad) {
        return None;
    }
    folder_name(&name).filter(|n| !n.is_empty())
}

/// [`load`] for readers that must not touch the file.
pub fn peek(data_dir: &Path) -> Result<Settings, String> {
    match std::fs::read_to_string(data_dir.join(FILE)) {
        Ok(text) => parse(&text).map_err(|e| format!("Ajustes de Quetzal dañados: {e}")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(e) => Err(format!("No se pudieron leer los ajustes de Quetzal: {e}")),
    }
}

/// Reads the settings. A damaged file is moved aside (so it is not overwritten) and reported.
pub fn load(data_dir: &Path) -> (Settings, Option<String>) {
    let path = data_dir.join(FILE);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (Settings::default(), None),
        Err(e) => {
            return (
                Settings::default(),
                Some(format!("No se pudieron leer los ajustes: {e}")),
            );
        }
    };
    match parse(&text) {
        Ok(settings) => (settings, None),
        Err(e) => {
            let aside = data_dir.join("settings.json.bad");
            let moved = std::fs::rename(&path, &aside).is_ok();
            let note = if moved {
                format!("Ajustes dañados, guardados en {}: {e}", aside.display())
            } else {
                format!("Ajustes dañados: {e}")
            };
            (Settings::default(), Some(note))
        }
    }
}

fn parse(text: &str) -> serde_json::Result<Settings> {
    let value: serde_json::Value = serde_json::from_str(text)?;
    // Before `editor.default_view` there was a `preview` switch.
    let preview = value["preview"].as_bool() == Some(true) && value["editor"].is_null();
    let mut settings: Settings = serde_json::from_value(value)?;
    if preview {
        settings.editor.default_view = View::Preview;
    }
    settings.sanitize();
    Ok(settings)
}

/// Writes through a temporary file, so a crash never leaves half a file.
pub fn save(data_dir: &Path, settings: &Settings) -> io::Result<()> {
    let text = serde_json::to_string_pretty(settings)?;
    let tmp = data_dir.join(format!("{FILE}.{}.tmp", std::process::id()));
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, data_dir.join(FILE))
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
