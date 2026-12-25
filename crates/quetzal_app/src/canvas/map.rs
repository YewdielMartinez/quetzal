//! The one place that turns the file's style into the words of `eco_sketch`.

use eco_canvas::{FillStyle, Head, Roundness, StrokeStyle, Style};
use eco_sketch as sketch;

pub fn fill(style: &Style) -> sketch::Fill {
    if !style.is_filled() {
        return sketch::Fill::None;
    }
    match style.fill_style {
        FillStyle::Solid => sketch::Fill::Solid,
        FillStyle::Hachure => sketch::Fill::Hachure,
        FillStyle::CrossHatch => sketch::Fill::CrossHatch,
        FillStyle::ZigZag => sketch::Fill::ZigZag,
    }
}

/// Types 1 and 2 are proportional, 3 is adaptive with its optional value.
pub fn roundness(round: Option<Roundness>) -> Option<sketch::Roundness> {
    round.map(|r| match r.kind {
        3 => sketch::Roundness::Adaptive(r.value),
        _ => sketch::Roundness::Proportional,
    })
}

pub fn stroke(style: StrokeStyle) -> sketch::StrokeStyle {
    match style {
        StrokeStyle::Solid => sketch::StrokeStyle::Solid,
        StrokeStyle::Dashed => sketch::StrokeStyle::Dashed,
        StrokeStyle::Dotted => sketch::StrokeStyle::Dotted,
    }
}

pub fn head(head: Head) -> Option<sketch::Head> {
    Some(match head {
        Head::None => return None,
        Head::Arrow => sketch::Head::Arrow,
        Head::Bar => sketch::Head::Bar,
        Head::Dot => sketch::Head::Dot,
        Head::Circle => sketch::Head::Circle,
        Head::CircleOutline => sketch::Head::CircleOutline,
        Head::Triangle => sketch::Head::Triangle,
        Head::TriangleOutline => sketch::Head::TriangleOutline,
        Head::Diamond => sketch::Head::Diamond,
        Head::DiamondOutline => sketch::Head::DiamondOutline,
        Head::CrowfootOne => sketch::Head::CrowfootOne,
        Head::CrowfootMany => sketch::Head::CrowfootMany,
        Head::CrowfootOneOrMany => sketch::Head::CrowfootOneOrMany,
    })
}

pub fn shaft(elbowed: bool, round: Option<Roundness>) -> sketch::Shaft {
    if elbowed {
        sketch::Shaft::Elbow
    } else if round.is_some() {
        sketch::Shaft::Curved
    } else {
        sketch::Shaft::Straight
    }
}

pub fn pen(style: &Style, seed: u32) -> sketch::Pen {
    sketch::Pen {
        roughness: style.roughness,
        seed,
        width: style.stroke_width,
        fill: fill(style),
        round: roundness(style.roundness),
        stroke: stroke(style.stroke_style),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundness_types_and_shafts() {
        let round = |kind, value| Some(Roundness { kind, value });
        assert_eq!(roundness(None), None);
        assert_eq!(
            roundness(round(1, None)),
            Some(sketch::Roundness::Proportional)
        );
        assert_eq!(
            roundness(round(2, None)),
            Some(sketch::Roundness::Proportional)
        );
        assert_eq!(
            roundness(round(3, Some(12.0))),
            Some(sketch::Roundness::Adaptive(Some(12.0)))
        );
        assert_eq!(shaft(true, round(2, None)), sketch::Shaft::Elbow);
        assert_eq!(shaft(false, round(2, None)), sketch::Shaft::Curved);
        assert_eq!(shaft(false, None), sketch::Shaft::Straight);
    }

    #[test]
    fn a_transparent_background_has_no_fill() {
        let mut style = Style {
            fill_style: FillStyle::CrossHatch,
            ..Style::default()
        };
        assert_eq!(fill(&style), sketch::Fill::None);
        style.background_color = "#ffc9c9".into();
        assert_eq!(fill(&style), sketch::Fill::CrossHatch);
        assert_eq!(head(Head::None), None);
        assert!(head(Head::TriangleOutline).is_some_and(sketch::Head::outline));
    }
}
