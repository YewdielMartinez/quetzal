use super::*;

const ALL: [AppIcon; 111] = [
    AppIcon::ConvertToTasks,
    AppIcon::Vault,
    AppIcon::Project,
    AppIcon::FolderMounted,
    AppIcon::Note,
    AppIcon::NoteTxt,
    AppIcon::NoteMemory,
    AppIcon::Attachment,
    AppIcon::Graph,
    AppIcon::Filter,
    AppIcon::FocusNode,
    AppIcon::Backlinks,
    AppIcon::UnlinkedMention,
    AppIcon::LinkDronte,
    AppIcon::LinkSelachi,
    AppIcon::SendTo,
    AppIcon::Bold,
    AppIcon::Italic,
    AppIcon::Heading,
    AppIcon::InlineCode,
    AppIcon::Checklist,
    AppIcon::TableAddRow,
    AppIcon::TableAddColumn,
    AppIcon::Task,
    AppIcon::Board,
    AppIcon::Plan,
    AppIcon::Document,
    AppIcon::TaskDone,
    AppIcon::TaskBlocked,
    AppIcon::Priority,
    AppIcon::Due,
    AppIcon::Claimed,
    AppIcon::Review,
    AppIcon::Canvas,
    AppIcon::FitAll,
    AppIcon::ToolSelect,
    AppIcon::ToolHand,
    AppIcon::ShapeRectangle,
    AppIcon::ShapeDiamond,
    AppIcon::ShapeEllipse,
    AppIcon::ShapeArrow,
    AppIcon::ShapeLine,
    AppIcon::ToolPencil,
    AppIcon::ToolText,
    AppIcon::ToolEraser,
    AppIcon::StrokeClean,
    AppIcon::StrokeHand,
    AppIcon::Undo,
    AppIcon::Redo,
    AppIcon::WidthThin,
    AppIcon::WidthBold,
    AppIcon::WidthExtraBold,
    AppIcon::FillHachure,
    AppIcon::FillCrossHatch,
    AppIcon::FillSolid,
    AppIcon::FillZigzag,
    AppIcon::EdgeSolid,
    AppIcon::EdgeDashed,
    AppIcon::EdgeDotted,
    AppIcon::CornerSharp,
    AppIcon::CornerRound,
    AppIcon::ArrowStraight,
    AppIcon::ArrowCurved,
    AppIcon::ArrowElbow,
    AppIcon::HeadNone,
    AppIcon::HeadArrow,
    AppIcon::HeadBar,
    AppIcon::HeadDot,
    AppIcon::HeadCircle,
    AppIcon::HeadCircleOutline,
    AppIcon::HeadTriangle,
    AppIcon::HeadTriangleOutline,
    AppIcon::HeadDiamond,
    AppIcon::HeadDiamondOutline,
    AppIcon::HeadCrowfootOne,
    AppIcon::HeadCrowfootMany,
    AppIcon::HeadCrowfootOneOrMany,
    AppIcon::FontHand,
    AppIcon::FontNormal,
    AppIcon::FontCode,
    AppIcon::TextLeft,
    AppIcon::TextCenter,
    AppIcon::TextRight,
    AppIcon::TextTop,
    AppIcon::TextMiddle,
    AppIcon::TextBottom,
    AppIcon::LayerBack,
    AppIcon::LayerBackward,
    AppIcon::LayerForward,
    AppIcon::LayerFront,
    AppIcon::AlignLeft,
    AppIcon::AlignCenter,
    AppIcon::AlignRight,
    AppIcon::AlignTop,
    AppIcon::AlignMiddle,
    AppIcon::AlignBottom,
    AppIcon::DistributeHorizontal,
    AppIcon::DistributeVertical,
    AppIcon::FlipHorizontal,
    AppIcon::FlipVertical,
    AppIcon::Duplicate,
    AppIcon::Palette,
    AppIcon::Group,
    AppIcon::Ungroup,
    AppIcon::Unlock,
    AppIcon::ToolCard,
    AppIcon::LinkShape,
    AppIcon::ToolImage,
    AppIcon::Import,
    AppIcon::ExportImage,
    AppIcon::ExportSvg,
];

/// Restores the global icon set when dropped, also when a test panics.
struct RestoreSet(IconSet);

impl Drop for RestoreSet {
    fn drop(&mut self) {
        mk_icons::set_icon_set(self.0);
    }
}

#[test]
fn every_icon_resolves_in_both_styles() {
    for which in ALL {
        // Exhaustive on purpose: a new variant fails to compile until it is listed in `ALL`.
        match which {
            AppIcon::Vault
            | AppIcon::Project
            | AppIcon::FolderMounted
            | AppIcon::Note
            | AppIcon::NoteTxt
            | AppIcon::NoteMemory
            | AppIcon::Attachment
            | AppIcon::Graph
            | AppIcon::Filter
            | AppIcon::FocusNode
            | AppIcon::Backlinks
            | AppIcon::UnlinkedMention
            | AppIcon::LinkDronte
            | AppIcon::LinkSelachi
            | AppIcon::SendTo
            | AppIcon::Bold
            | AppIcon::Italic
            | AppIcon::Heading
            | AppIcon::InlineCode
            | AppIcon::Checklist
            | AppIcon::TableAddRow
            | AppIcon::TableAddColumn
            | AppIcon::Task
            | AppIcon::Board
            | AppIcon::Plan
            | AppIcon::Document
            | AppIcon::TaskDone
            | AppIcon::TaskBlocked
            | AppIcon::Priority
            | AppIcon::Due
            | AppIcon::Claimed
            | AppIcon::Review
            | AppIcon::Canvas
            | AppIcon::FitAll
            | AppIcon::ToolSelect
            | AppIcon::ToolHand
            | AppIcon::ShapeRectangle
            | AppIcon::ShapeDiamond
            | AppIcon::ShapeEllipse
            | AppIcon::ShapeArrow
            | AppIcon::ShapeLine
            | AppIcon::ToolPencil
            | AppIcon::ToolText
            | AppIcon::ToolEraser
            | AppIcon::StrokeClean
            | AppIcon::StrokeHand
            | AppIcon::Undo
            | AppIcon::Redo
            | AppIcon::WidthThin
            | AppIcon::WidthBold
            | AppIcon::WidthExtraBold
            | AppIcon::FillHachure
            | AppIcon::FillCrossHatch
            | AppIcon::FillSolid
            | AppIcon::FillZigzag
            | AppIcon::EdgeSolid
            | AppIcon::EdgeDashed
            | AppIcon::EdgeDotted
            | AppIcon::CornerSharp
            | AppIcon::CornerRound
            | AppIcon::ArrowStraight
            | AppIcon::ArrowCurved
            | AppIcon::ArrowElbow
            | AppIcon::HeadNone
            | AppIcon::HeadArrow
            | AppIcon::HeadBar
            | AppIcon::HeadDot
            | AppIcon::HeadCircle
            | AppIcon::HeadCircleOutline
            | AppIcon::HeadTriangle
            | AppIcon::HeadTriangleOutline
            | AppIcon::HeadDiamond
            | AppIcon::HeadDiamondOutline
            | AppIcon::HeadCrowfootOne
            | AppIcon::HeadCrowfootMany
            | AppIcon::HeadCrowfootOneOrMany
            | AppIcon::FontHand
            | AppIcon::FontNormal
            | AppIcon::FontCode
            | AppIcon::TextLeft
            | AppIcon::TextCenter
            | AppIcon::TextRight
            | AppIcon::TextTop
            | AppIcon::TextMiddle
            | AppIcon::TextBottom
            | AppIcon::LayerBack
            | AppIcon::LayerBackward
            | AppIcon::LayerForward
            | AppIcon::LayerFront
            | AppIcon::AlignLeft
            | AppIcon::AlignCenter
            | AppIcon::AlignRight
            | AppIcon::AlignTop
            | AppIcon::AlignMiddle
            | AppIcon::AlignBottom
            | AppIcon::DistributeHorizontal
            | AppIcon::DistributeVertical
            | AppIcon::FlipHorizontal
            | AppIcon::FlipVertical
            | AppIcon::Duplicate
            | AppIcon::Palette
            | AppIcon::Group
            | AppIcon::Ungroup
            | AppIcon::Unlock
            | AppIcon::ToolCard
            | AppIcon::LinkShape
            | AppIcon::ToolImage
            | AppIcon::Import
            | AppIcon::ExportImage
            | AppIcon::ExportSvg
            | AppIcon::ConvertToTasks => {}
        }
        for (set, own, motion) in [
            (IconSet::Pixel, "quetzal/", "icons/"),
            (IconSet::Stroke, "quetzal-stroke/", "icons-stroke/"),
        ] {
            let path = which
                .file_in(set)
                .unwrap_or_else(|| which.source().1.path_in(set));
            assert!(
                path.starts_with(own) || path.starts_with(motion),
                "{which:?} in {set:?} resolved to {path}"
            );
            assert!(
                Assets.load(path).ok().flatten().is_some(),
                "{path} is not embedded"
            );
        }
    }
}

#[test]
fn file_follows_the_active_set() {
    let _restore = RestoreSet(mk_icons::icon_set());
    mk_icons::set_icon_set(IconSet::Stroke);
    assert_eq!(
        AppIcon::Vault.file(),
        AppIcon::Vault.file_in(IconSet::Stroke)
    );
    assert!(AppIcon::Vault
        .file()
        .is_some_and(|p| p.starts_with("quetzal-stroke/")));
    mk_icons::set_icon_set(IconSet::Pixel);
    assert!(AppIcon::Vault
        .file()
        .is_some_and(|p| p.starts_with("quetzal/")));
}

#[test]
fn style_maps_to_its_set() {
    assert_eq!(icon_set_for(IconStyle::Pixel), IconSet::Pixel);
    assert_eq!(icon_set_for(IconStyle::Stroke), IconSet::Stroke);
}
