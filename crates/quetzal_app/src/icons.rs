//! The one place that maps Quetzal's icons to files. Each name uses `assets/icons/<name>.svg`
//! (pixel) or `assets/icons-stroke/<name>.svg` (line), whichever style is active, when the build
//! found it; else the motion-kit icon of the same style.

use std::borrow::Cow;

use gpui::{App, AssetSource, Hsla, SharedString, Svg};
use mk_icons::{Icon, IconSet};

use crate::settings::IconStyle;

include!(concat!(env!("OUT_DIR"), "/assets.rs"));

pub const LOGO_PATH: &str = "brand/logo.png";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppIcon {
    Vault,
    Project,
    FolderMounted,
    Note,
    NoteTxt,
    NoteMemory,
    Attachment,
    Graph,
    Filter,
    FocusNode,
    Backlinks,
    UnlinkedMention,
    LinkDronte,
    LinkSelachi,
    SendTo,
    Bold,
    Italic,
    Heading,
    InlineCode,
    Checklist,
    TableAddRow,
    TableAddColumn,
    Task,
    Board,
    Plan,
    Document,
    TaskDone,
    TaskBlocked,
    Priority,
    Due,
    Claimed,
    Review,
    Canvas,
    FitAll,
    ToolSelect,
    ToolHand,
    ShapeRectangle,
    ShapeDiamond,
    ShapeEllipse,
    ShapeArrow,
    ShapeLine,
    ToolPencil,
    ToolText,
    ToolEraser,
    StrokeClean,
    StrokeHand,
    Undo,
    Redo,
    WidthThin,
    WidthBold,
    WidthExtraBold,
    FillHachure,
    FillCrossHatch,
    FillSolid,
    FillZigzag,
    EdgeSolid,
    EdgeDashed,
    EdgeDotted,
    CornerSharp,
    CornerRound,
    ArrowStraight,
    ArrowCurved,
    ArrowElbow,
    HeadNone,
    HeadArrow,
    HeadBar,
    HeadDot,
    HeadCircle,
    HeadCircleOutline,
    HeadTriangle,
    HeadTriangleOutline,
    HeadDiamond,
    HeadDiamondOutline,
    HeadCrowfootOne,
    HeadCrowfootMany,
    HeadCrowfootOneOrMany,
    FontHand,
    FontNormal,
    FontCode,
    TextLeft,
    TextCenter,
    TextRight,
    TextTop,
    TextMiddle,
    TextBottom,
    LayerBack,
    LayerBackward,
    LayerForward,
    LayerFront,
    AlignLeft,
    AlignCenter,
    AlignRight,
    AlignTop,
    AlignMiddle,
    AlignBottom,
    DistributeHorizontal,
    DistributeVertical,
    FlipHorizontal,
    FlipVertical,
    Duplicate,
    Palette,
    Group,
    Ungroup,
    Unlock,
    ToolCard,
    LinkShape,
    ToolImage,
    Import,
    ExportImage,
    ExportSvg,
    ConvertToTasks,
}

impl AppIcon {
    pub const fn source(self) -> (&'static str, Icon) {
        match self {
            Self::Vault => ("vault", Icon::Archive),
            Self::Project => ("project", Icon::Folder),
            Self::FolderMounted => ("folder-mounted", Icon::FolderPlus),
            Self::Note => ("note", Icon::Note),
            Self::NoteTxt => ("note-txt", Icon::Snippet),
            Self::NoteMemory => ("note-memory", Icon::Sparkle),
            Self::Attachment => ("attachment", Icon::Link),
            Self::Graph => ("graph", Icon::Map),
            Self::Filter => ("filter", Icon::Search),
            Self::FocusNode => ("focus-node", Icon::Node),
            Self::Backlinks => ("backlinks", Icon::Reply),
            Self::UnlinkedMention => ("unlinked-mention", Icon::Link),
            Self::LinkDronte => ("link-dronte", Icon::Grid),
            Self::LinkSelachi => ("link-selachi", Icon::Chat),
            Self::SendTo => ("send-to", Icon::Send),
            Self::Bold => ("bold", Icon::Edit),
            Self::Italic => ("italic", Icon::Edit),
            Self::Heading => ("heading", Icon::Edit),
            Self::InlineCode => ("inline-code", Icon::Terminal),
            Self::Checklist => ("checklist", Icon::Check),
            Self::TableAddRow => ("table-add-row", Icon::Plus),
            Self::TableAddColumn => ("table-add-column", Icon::Plus),
            Self::Task => ("task", Icon::Check),
            Self::Board => ("board", Icon::Grid),
            Self::Plan => ("plan", Icon::Map),
            Self::Document => ("document", Icon::Note),
            Self::TaskDone => ("task-done", Icon::CheckCircle),
            Self::TaskBlocked => ("task-blocked", Icon::Lock),
            Self::Priority => ("priority", Icon::Flag),
            Self::Due => ("due", Icon::Calendar),
            Self::Claimed => ("claimed", Icon::Agents),
            Self::Review => ("review", Icon::Review),
            Self::Canvas => ("canvas", Icon::Grid),
            Self::ConvertToTasks => ("convert-to-tasks", Icon::Check),
            Self::FitAll => ("fit-all", Icon::Search),
            Self::ToolSelect => ("tool-select", Icon::Node),
            Self::ToolHand => ("tool-hand", Icon::Grid),
            Self::ShapeRectangle => ("shape-rectangle", Icon::Grid),
            Self::ShapeDiamond => ("shape-diamond", Icon::Grid),
            Self::ShapeEllipse => ("shape-ellipse", Icon::Node),
            Self::ShapeArrow => ("shape-arrow", Icon::Send),
            Self::ShapeLine => ("shape-line", Icon::Link),
            Self::ToolPencil => ("tool-pencil", Icon::Edit),
            Self::ToolText => ("tool-text", Icon::Note),
            Self::ToolEraser => ("tool-eraser", Icon::Trash),
            Self::StrokeClean => ("stroke-clean", Icon::Grid),
            Self::StrokeHand => ("stroke-hand", Icon::Edit),
            Self::Undo => ("undo", Icon::Reply),
            Self::Redo => ("redo", Icon::Send),
            Self::WidthThin => ("width-thin", Icon::Edit),
            Self::WidthBold => ("width-bold", Icon::Edit),
            Self::WidthExtraBold => ("width-extra-bold", Icon::Edit),
            Self::FillHachure => ("fill-hachure", Icon::Grid),
            Self::FillCrossHatch => ("fill-cross-hatch", Icon::Grid),
            Self::FillSolid => ("fill-solid", Icon::Grid),
            Self::FillZigzag => ("fill-zigzag", Icon::Grid),
            Self::EdgeSolid => ("edge-solid", Icon::Link),
            Self::EdgeDashed => ("edge-dashed", Icon::Link),
            Self::EdgeDotted => ("edge-dotted", Icon::Link),
            Self::CornerSharp => ("corner-sharp", Icon::Grid),
            Self::CornerRound => ("corner-round", Icon::Grid),
            Self::ArrowStraight => ("arrow-straight", Icon::Send),
            Self::ArrowCurved => ("arrow-curved", Icon::Send),
            Self::ArrowElbow => ("arrow-elbow", Icon::Send),
            Self::HeadNone => ("head-none", Icon::Send),
            Self::HeadArrow => ("head-arrow", Icon::Send),
            Self::HeadBar => ("head-bar", Icon::Send),
            Self::HeadDot => ("head-dot", Icon::Send),
            Self::HeadCircle => ("head-dot", Icon::Send),
            Self::HeadCircleOutline => ("head-circle-outline", Icon::Send),
            Self::HeadTriangle => ("head-triangle", Icon::Send),
            Self::HeadTriangleOutline => ("head-triangle-outline", Icon::Send),
            Self::HeadDiamond => ("head-diamond", Icon::Send),
            Self::HeadDiamondOutline => ("head-diamond-outline", Icon::Send),
            Self::HeadCrowfootOne => ("head-crowfoot-one", Icon::Send),
            Self::HeadCrowfootMany => ("head-crowfoot-many", Icon::Send),
            Self::HeadCrowfootOneOrMany => ("head-crowfoot-one-or-many", Icon::Send),
            Self::FontHand => ("font-hand", Icon::Edit),
            Self::FontNormal => ("font-normal", Icon::Edit),
            Self::FontCode => ("font-code", Icon::Terminal),
            Self::TextLeft => ("text-align-left", Icon::Edit),
            Self::TextCenter => ("text-align-center", Icon::Edit),
            Self::TextRight => ("text-align-right", Icon::Edit),
            Self::TextTop => ("text-top", Icon::Edit),
            Self::TextMiddle => ("text-middle", Icon::Edit),
            Self::TextBottom => ("text-bottom", Icon::Edit),
            Self::LayerBack => ("layer-back", Icon::Grid),
            Self::LayerBackward => ("layer-backward", Icon::Grid),
            Self::LayerForward => ("layer-forward", Icon::Grid),
            Self::LayerFront => ("layer-front", Icon::Grid),
            Self::AlignLeft => ("align-left", Icon::Grid),
            Self::AlignCenter => ("align-center", Icon::Grid),
            Self::AlignRight => ("align-right", Icon::Grid),
            Self::AlignTop => ("align-top", Icon::Grid),
            Self::AlignMiddle => ("align-middle", Icon::Grid),
            Self::AlignBottom => ("align-bottom", Icon::Grid),
            Self::DistributeHorizontal => ("distribute-horizontal", Icon::Grid),
            Self::DistributeVertical => ("distribute-vertical", Icon::Grid),
            Self::FlipHorizontal => ("flip-horizontal", Icon::Reply),
            Self::FlipVertical => ("flip-vertical", Icon::Reply),
            Self::Duplicate => ("duplicate", Icon::Plus),
            Self::Palette => ("palette", Icon::Grid),
            Self::Group => ("group", Icon::Grid),
            Self::Ungroup => ("ungroup", Icon::Grid),
            Self::Unlock => ("unlock", Icon::Lock),
            Self::ToolCard => ("tool-card", Icon::Note),
            Self::LinkShape => ("link-shape", Icon::Link),
            Self::ToolImage => ("tool-image", Icon::Image),
            Self::Import => ("import", Icon::Download),
            Self::ExportImage => ("export-image", Icon::Image),
            Self::ExportSvg => ("export-svg", Icon::Image),
        }
    }

    /// The embedded Quetzal file of this icon in `set`, if the build found one. Allocation-free:
    /// the table is static and the paths are borrowed from it.
    pub fn file_in(self, set: IconSet) -> Option<&'static str> {
        let name = self.source().0;
        let prefix = style_prefix(set);
        QUETZAL_ICONS.iter().map(|(path, _)| *path).find(|path| {
            path.strip_prefix(prefix)
                .and_then(|p| p.strip_suffix(".svg"))
                == Some(name)
        })
    }

    /// [`Self::file_in`] for the active icon set. Runs on every render.
    pub fn file(self) -> Option<&'static str> {
        self.file_in(mk_icons::icon_set())
    }
}

/// The asset path prefix of `set`'s Quetzal folder.
fn style_prefix(set: IconSet) -> &'static str {
    match set {
        IconSet::Pixel => "quetzal/",
        IconSet::Stroke => "quetzal-stroke/",
    }
}

/// The icon set a setting asks for.
pub const fn icon_set_for(style: IconStyle) -> IconSet {
    match style {
        IconStyle::Pixel => IconSet::Pixel,
        IconStyle::Stroke => IconSet::Stroke,
    }
}

/// Makes `style` the icon set of every window: at startup, and when the setting changes. The
/// windows redraw at once; nothing happens when the set is already the one asked for.
pub fn apply_style(style: IconStyle, cx: &mut App) {
    let set = icon_set_for(style);
    if mk_icons::icon_set() != set {
        mk_icons::set_icon_set(set);
        cx.refresh_windows();
    }
}

/// The icon in the active style: Quetzal's file, else motion-kit's icon of that style.
pub fn icon(which: AppIcon, size: f32, color: impl Into<Hsla>) -> Svg {
    match which.file() {
        Some(path) => mk_icons::icon_at(path, size, color),
        None => mk_icons::icon(which.source().1, size, color),
    }
}

/// The asset [`icon`] draws, for what paints it by hand.
pub fn path(which: AppIcon) -> SharedString {
    match which.file() {
        Some(path) => path.into(),
        None => which.source().1.path().into(),
    }
}

/// motion-kit's command palette only takes its own icons: these, which nothing here shows, are
/// served with Quetzal's files.
const LENT: [(&str, &str, Icon); 4] = [
    ("stage", "canvas", Icon::Stage),
    ("unstage", "task", Icon::Unstage),
    ("heart", "plan", Icon::Heart),
    ("doctor", "document", Icon::Doctor),
];

/// `which` as a motion-kit icon.
pub fn lent(which: AppIcon) -> Icon {
    let (name, fallback) = which.source();
    LENT.iter()
        .find(|(_, ours, _)| *ours == name)
        .map_or(fallback, |(.., icon)| *icon)
}

/// The Quetzal file that stands for `path`, when it is a lent icon.
fn borrowed(path: &str) -> Option<&'static [u8]> {
    let (folder, file) = path.split_once('/')?;
    let (_, ours, _) = LENT
        .iter()
        .find(|(theirs, ..)| file.strip_suffix(".svg") == Some(theirs))?;
    let folder = match folder {
        "icons" => "quetzal",
        "icons-stroke" => "quetzal-stroke",
        _ => return None,
    };
    let wanted = format!("{folder}/{ours}.svg");
    QUETZAL_ICONS
        .iter()
        .find(|(p, _)| *p == wanted)
        .map(|(_, bytes)| *bytes)
}

/// motion-kit's icons plus Quetzal's.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        if path == LOGO_PATH {
            return Ok(LOGO.map(Cow::Borrowed));
        }
        if let Some((_, bytes)) = QUETZAL_ICONS.iter().find(|(p, _)| *p == path) {
            return Ok(Some(Cow::Borrowed(*bytes)));
        }
        if let Some(bytes) = borrowed(path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        mk_icons::Assets.load(path)
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        let mut all: Vec<SharedString> = QUETZAL_ICONS
            .iter()
            .filter(|(p, _)| p.starts_with(path))
            .map(|(p, _)| SharedString::from(*p))
            .collect();
        all.extend(mk_icons::Assets.list(path)?);
        Ok(all)
    }
}

#[cfg(test)]
#[path = "icons_tests.rs"]
mod tests;
