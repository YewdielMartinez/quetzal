//! The tools of the whiteboard, their keys and names, and the look new elements take.

use crate::icons::AppIcon;
use crate::settings::CanvasStroke;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    #[default]
    Select,
    Hand,
    Rectangle,
    Diamond,
    Ellipse,
    Arrow,
    Line,
    Pencil,
    Text,
    Eraser,
}

impl Tool {
    pub const ALL: [Self; 10] = [
        Self::Select,
        Self::Hand,
        Self::Rectangle,
        Self::Diamond,
        Self::Ellipse,
        Self::Arrow,
        Self::Line,
        Self::Pencil,
        Self::Text,
        Self::Eraser,
    ];

    /// The tool of a letter or number key, as in Excalidraw.
    pub fn of_key(key: &str) -> Option<Self> {
        Some(match key {
            "v" | "1" => Self::Select,
            "h" => Self::Hand,
            "r" | "2" => Self::Rectangle,
            "d" | "3" => Self::Diamond,
            "o" | "4" => Self::Ellipse,
            "a" | "5" => Self::Arrow,
            "l" | "6" => Self::Line,
            "p" | "7" => Self::Pencil,
            "t" | "8" => Self::Text,
            "e" | "0" => Self::Eraser,
            _ => return None,
        })
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::Select => "tool-select",
            Self::Hand => "tool-hand",
            Self::Rectangle => "tool-rectangle",
            Self::Diamond => "tool-diamond",
            Self::Ellipse => "tool-ellipse",
            Self::Arrow => "tool-arrow",
            Self::Line => "tool-line",
            Self::Pencil => "tool-pencil",
            Self::Text => "tool-text",
            Self::Eraser => "tool-eraser",
        }
    }

    pub const fn tooltip(self) -> &'static str {
        match self {
            Self::Select => "Seleccionar (V o 1)",
            Self::Hand => "Mano, mover la vista (H)",
            Self::Rectangle => "Rectángulo (R o 2)",
            Self::Diamond => "Rombo (D o 3)",
            Self::Ellipse => "Elipse (O o 4)",
            Self::Arrow => "Flecha (A o 5)",
            Self::Line => "Línea (L o 6)",
            Self::Pencil => "Lápiz (P o 7)",
            Self::Text => "Texto (T u 8)",
            Self::Eraser => "Borrador (E o 0)",
        }
    }

    pub const fn icon(self) -> AppIcon {
        match self {
            Self::Select => AppIcon::ToolSelect,
            Self::Hand => AppIcon::ToolHand,
            Self::Rectangle => AppIcon::ShapeRectangle,
            Self::Diamond => AppIcon::ShapeDiamond,
            Self::Ellipse => AppIcon::ShapeEllipse,
            Self::Arrow => AppIcon::ShapeArrow,
            Self::Line => AppIcon::ShapeLine,
            Self::Pencil => AppIcon::ToolPencil,
            Self::Text => AppIcon::ToolText,
            Self::Eraser => AppIcon::ToolEraser,
        }
    }
}

impl CanvasStroke {
    pub fn roughness(self) -> f64 {
        match self {
            Self::Clean => 0.0,
            Self::Hand => 1.0,
        }
    }

    /// Excalidraw's `fontFamily`: 2 is the normal font, 5 the hand written one.
    pub fn font_family(self) -> u32 {
        match self {
            Self::Clean => 2,
            Self::Hand => 5,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_its_keys_and_name() {
        let keys = ["v1", "h", "r2", "d3", "o4", "a5", "l6", "p7", "t8", "e0"];
        for (tool, keys) in Tool::ALL.into_iter().zip(keys) {
            for key in keys.chars() {
                assert_eq!(Tool::of_key(&key.to_string()), Some(tool));
            }
        }
        assert_eq!(Tool::of_key("q"), None);
        assert_eq!(Tool::of_key("enter"), None);
    }
}
