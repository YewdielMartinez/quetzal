//! The floating properties panel, at the left of the board, under the tools and above the zoom.
//! Each section shows only when it applies; mixed values light nothing.

use eco_canvas::{FillStyle, StrokeStyle, TextAlign, VerticalAlign};
use gpui::{
    div, prelude::*, px, AnyElement, ClickEvent, Context, Div, ElementId, Hsla, SharedString,
    Stateful,
};
use mk_icons::Icon;
use mk_ui::{Slider, Tooltip};

use super::flyout::{head_icon, FLYOUT_W};
use crate::canvas::look::ArrowType;
use crate::canvas::props::{Choice, Props, Shown};
use crate::canvas::{CanvasView, Flyout};
use crate::icons::{self, AppIcon};
use crate::settings::CanvasStroke;

const PANEL_W: f32 = 214.0;
/// On a narrow board the panel gives up width and its rows wrap sooner.
const NARROW_PANEL_W: f32 = 162.0;
const NARROW: f32 = 460.0;
const PAD: f32 = 9.0;
pub(super) const CELL: f32 = 28.0;
/// Room left for the zoom control.
const BOTTOM: f32 = 48.0;

pub(super) const STROKES: [(&str, &str); 5] = [
    ("#1e1e1e", "Negro"),
    ("#e03131", "Rojo"),
    ("#2f9e44", "Verde"),
    ("#1971c2", "Azul"),
    ("#f08c00", "Naranja"),
];
pub(super) const BACKGROUNDS: [(&str, &str); 5] = [
    ("transparent", "Sin fondo"),
    ("#ffc9c9", "Rojo claro"),
    ("#b2f2bb", "Verde claro"),
    ("#a5d8ff", "Azul claro"),
    ("#ffec99", "Amarillo claro"),
];

/// A button of the panel: an icon or a short word.
pub(super) enum Face {
    Icon(AppIcon),
    Mk(Icon),
    Word(&'static str),
}

impl CanvasView {
    pub(super) fn cell(
        &self,
        id: impl Into<SharedString>,
        face: Face,
        tooltip: impl Into<SharedString>,
        chosen: bool,
    ) -> Stateful<Div> {
        let theme = self.theme();
        let c = theme.colors;
        let id: SharedString = id.into();
        #[cfg(test)]
        self.drawn.borrow_mut().push(id.to_string());
        let selector = id.clone();
        let color: Hsla = if chosen { c.accent } else { c.text }.into();
        let content = match face {
            Face::Icon(icon) => icons::icon(icon, 16.0, color).into_any_element(),
            Face::Mk(icon) => mk_icons::icon(icon, 15.0, color).into_any_element(),
            Face::Word(word) => div()
                .text_size(px(theme.typography.ui_size_sm))
                .text_color(color)
                .child(word)
                .into_any_element(),
        };
        div()
            .id(ElementId::from(id))
            .debug_selector(move || selector.to_string())
            .flex_none()
            .size(px(CELL))
            .rounded(px(8.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .when(chosen, |d| d.bg(c.surface_3))
            .hover(move |s| s.bg(c.surface_3))
            .tooltip(Tooltip::text(&theme, tooltip.into()))
            .child(content)
    }

    fn pick(
        &self,
        id: impl Into<SharedString>,
        face: Face,
        tooltip: &'static str,
        chosen: bool,
        choice: Choice,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.cell(id, face, tooltip, chosen)
            .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                window.focus(&view.focus);
                view.choose(choice.clone(), window, cx);
            }))
            .into_any_element()
    }

    /// A titled row of the panel.
    pub(super) fn section(
        &self,
        id: &'static str,
        title: &'static str,
        cells: Vec<AnyElement>,
    ) -> AnyElement {
        let theme = self.theme();
        #[cfg(test)]
        self.drawn.borrow_mut().push(id.into());
        div()
            .debug_selector(move || id.into())
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .text_size(px(10.5))
                    .whitespace_nowrap()
                    .text_color(theme.colors.muted)
                    .child(title),
            )
            .child(
                div()
                    // A width of its own, or the height is measured one cell per line.
                    .w(px(self.row_width()))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .children(cells),
            )
            .into_any_element()
    }

    fn colors(
        &self,
        flyout: Flyout,
        value: &Shown<String>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (prefix, list) = match flyout {
            Flyout::Stroke => ("prop-stroke", STROKES),
            _ => ("prop-bg", BACKGROUNDS),
        };
        let mut cells: Vec<AnyElement> = list
            .into_iter()
            .enumerate()
            .map(|(i, (hex, name))| {
                let chosen = value.value().is_some_and(|v| v.eq_ignore_ascii_case(hex));
                self.swatch(format!("{prefix}-{i}"), hex, name, chosen)
                    .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                        window.focus(&view.focus);
                        view.choose(color_choice(flyout, hex), window, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        let open = self.flyout == Some(flyout);
        cells.push(
            self.cell(
                format!("{prefix}-more"),
                Face::Icon(AppIcon::Palette),
                "Más colores",
                open,
            )
            .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                window.focus(&view.focus);
                view.open_flyout(flyout, cx);
            }))
            .into_any_element(),
        );
        cells
    }

    /// The sections of `props`, in the order of Excalidraw.
    fn sections(&self, props: &Props, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        if props.stroke.visible() {
            let cells = self.colors(Flyout::Stroke, &props.stroke, cx);
            out.push(self.section("section-stroke", "Trazo", cells));
        }
        if props.background.visible() {
            let cells = self.colors(Flyout::Background, &props.background, cx);
            out.push(self.section("section-background", "Fondo", cells));
        }
        if props.fill.visible() {
            let cells = [
                (FillStyle::Hachure, AppIcon::FillHachure, "Rayado"),
                (FillStyle::CrossHatch, AppIcon::FillCrossHatch, "Cruzado"),
                (FillStyle::ZigZag, AppIcon::FillZigzag, "Zigzag"),
                (FillStyle::Solid, AppIcon::FillSolid, "Sólido"),
            ]
            .into_iter()
            .map(|(fill, icon, tip)| {
                let chosen = props.fill.is(&fill);
                let id = format!("prop-fill-{}", fill.as_str());
                self.pick(id, Face::Icon(icon), tip, chosen, Choice::Fill(fill), cx)
            })
            .collect();
            out.push(self.section("section-fill", "Relleno", cells));
        }
        if props.width.visible() {
            let cells = [
                (1, AppIcon::WidthThin, "Fino"),
                (2, AppIcon::WidthBold, "Grueso"),
                (4, AppIcon::WidthExtraBold, "Muy grueso"),
            ]
            .into_iter()
            .map(|(width, icon, tip)| {
                let chosen = props.width.is(&f64::from(width));
                let id = format!("prop-width-{width}");
                self.pick(id, Face::Icon(icon), tip, chosen, Choice::Width(width), cx)
            })
            .collect();
            out.push(self.section("section-width", "Grosor", cells));
        }
        if props.line.visible() {
            let cells = [
                (StrokeStyle::Solid, AppIcon::EdgeSolid, "Continua"),
                (StrokeStyle::Dashed, AppIcon::EdgeDashed, "Discontinua"),
                (StrokeStyle::Dotted, AppIcon::EdgeDotted, "Punteada"),
            ]
            .into_iter()
            .map(|(line, icon, tip)| {
                let chosen = props.line.is(&line);
                let id = format!("prop-line-{}", line.as_str());
                self.pick(id, Face::Icon(icon), tip, chosen, Choice::Line(line), cx)
            })
            .collect();
            out.push(self.section("section-line", "Línea", cells));
        }
        if props.sloppiness.visible() {
            let cells = [
                (
                    CanvasStroke::Clean,
                    "prop-clean",
                    AppIcon::StrokeClean,
                    "Limpio",
                ),
                (
                    CanvasStroke::Hand,
                    "prop-hand",
                    AppIcon::StrokeHand,
                    "A mano",
                ),
            ]
            .into_iter()
            .map(|(pen, id, icon, tip)| {
                self.cell(id, Face::Icon(icon), tip, props.sloppiness.is(&pen))
                    .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                        window.focus(&view.focus);
                        view.set_pen(pen, window, cx);
                    }))
                    .into_any_element()
            })
            .collect();
            out.push(self.section("section-sloppiness", "Estilo", cells));
        }
        if props.round.visible() {
            let cells = [
                (false, "prop-sharp", AppIcon::CornerSharp, "Esquinas rectas"),
                (
                    true,
                    "prop-round",
                    AppIcon::CornerRound,
                    "Esquinas redondas",
                ),
            ]
            .into_iter()
            .map(|(round, id, icon, tip)| {
                let chosen = props.round.is(&round);
                self.pick(id, Face::Icon(icon), tip, chosen, Choice::Round(round), cx)
            })
            .collect();
            out.push(self.section("section-corners", "Esquinas", cells));
        }
        if props.arrow.visible() {
            let mut cells: Vec<AnyElement> = [
                (
                    ArrowType::Straight,
                    "prop-arrow-straight",
                    AppIcon::ArrowStraight,
                    "Flecha recta",
                ),
                (
                    ArrowType::Curved,
                    "prop-arrow-curved",
                    AppIcon::ArrowCurved,
                    "Flecha curva",
                ),
                (
                    ArrowType::Elbow,
                    "prop-arrow-elbow",
                    AppIcon::ArrowElbow,
                    "Flecha en ángulo",
                ),
            ]
            .into_iter()
            .map(|(kind, id, icon, tip)| {
                let chosen = props.arrow.is(&kind);
                self.pick(id, Face::Icon(icon), tip, chosen, Choice::Arrow(kind), cx)
            })
            .collect();
            // The two ends, each with its picker.
            cells.push(div().w(px(10.0)).into_any_element());
            for (flyout, id, value, tip) in [
                (
                    Flyout::StartHead,
                    "prop-head-start",
                    &props.start_head,
                    "Punta inicial",
                ),
                (
                    Flyout::EndHead,
                    "prop-head-end",
                    &props.end_head,
                    "Punta final",
                ),
            ] {
                let face = value
                    .value()
                    .map_or(Face::Word("…"), |&h| Face::Icon(head_icon(h).0));
                let cell = self
                    .cell(id, face, tip, self.flyout == Some(flyout))
                    // The start points the other way.
                    .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                        window.focus(&view.focus);
                        view.open_flyout(flyout, cx);
                    }));
                cells.push(cell.into_any_element());
            }
            out.push(self.section("section-arrow", "Flecha y puntas", cells));
        }
        if props.family.visible() {
            let cells = [
                (5, "prop-font-hand", AppIcon::FontHand, "Manuscrita"),
                (2, "prop-font-normal", AppIcon::FontNormal, "Normal"),
                (8, "prop-font-code", AppIcon::FontCode, "Código"),
            ]
            .into_iter()
            .map(|(family, id, icon, tip)| {
                let chosen = props.family.is(&family);
                self.pick(
                    id,
                    Face::Icon(icon),
                    tip,
                    chosen,
                    Choice::Family(family),
                    cx,
                )
            })
            .collect();
            out.push(self.section("section-font", "Letra", cells));
        }
        if props.size.visible() {
            let cells = [
                (16, "S", "Pequeña"),
                (20, "M", "Mediana"),
                (28, "L", "Grande"),
                (36, "XL", "Muy grande"),
            ]
            .into_iter()
            .map(|(size, word, tip)| {
                let chosen = props.size.is(&f64::from(size));
                let id = format!("prop-size-{size}");
                self.pick(id, Face::Word(word), tip, chosen, Choice::Size(size), cx)
            })
            .collect();
            out.push(self.section("section-size", "Tamaño de letra", cells));
        }
        if props.align.visible() {
            let mut cells: Vec<AnyElement> = [
                (TextAlign::Left, AppIcon::TextLeft, "Texto a la izquierda"),
                (TextAlign::Center, AppIcon::TextCenter, "Texto centrado"),
                (TextAlign::Right, AppIcon::TextRight, "Texto a la derecha"),
            ]
            .into_iter()
            .map(|(align, icon, tip)| {
                let chosen = props.align.is(&align);
                let id = format!("prop-align-{}", align.as_str());
                self.pick(id, Face::Icon(icon), tip, chosen, Choice::Align(align), cx)
            })
            .collect();
            if props.vertical.visible() {
                cells.push(div().w(px(10.0)).into_any_element());
                for (align, icon, tip) in [
                    (VerticalAlign::Top, AppIcon::TextTop, "Texto arriba"),
                    (VerticalAlign::Middle, AppIcon::TextMiddle, "Texto en medio"),
                    (VerticalAlign::Bottom, AppIcon::TextBottom, "Texto abajo"),
                ] {
                    let chosen = props.vertical.is(&align);
                    let id = format!("prop-valign-{}", align.as_str());
                    let choice = Choice::Vertical(align);
                    cells.push(self.pick(id, Face::Icon(icon), tip, chosen, choice, cx));
                }
            }
            out.push(self.section("section-align", "Alineación", cells));
        }
        if props.opacity.visible() {
            out.push(self.opacity(&props.opacity, cx));
        }
        if props.units > 0 {
            out.extend(self.selection_sections(props, cx));
        }
        out
    }

    fn opacity(&self, value: &Shown<f64>, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme();
        let weak = cx.weak_entity();
        let width = self.row_width();
        let mixed = value.value().is_none();
        let title = value.value().map_or_else(
            || "Opacidad: varios valores".to_string(),
            |v| format!("Opacidad: {v:.0} %"),
        );
        let slider = Slider::new("prop-opacity-slider", &theme)
            .range(0.0, 100.0)
            .step(10.0)
            .value(value.value().copied().unwrap_or(0.0) as f32)
            .width(width)
            .bubble(false)
            .focusable(false)
            .on_change(move |v, window, cx| {
                // A failed update means the window is gone.
                let _ = weak.update(cx, |view, cx| {
                    view.choose(Choice::Opacity(v.round() as u32), window, cx);
                });
            });
        #[cfg(test)]
        self.drawn.borrow_mut().push("section-opacity".into());
        div()
            .debug_selector(|| "section-opacity".into())
            .flex_none()
            .flex()
            .flex_col()
            .child(
                div()
                    .text_size(px(10.5))
                    .whitespace_nowrap()
                    .text_color(theme.colors.muted)
                    .child(title),
            )
            .child(
                div()
                    .debug_selector(|| "prop-opacity".into())
                    .h(px(30.0))
                    .flex()
                    .items_center()
                    // Faded: no one value to show.
                    .when(mixed, |d| d.opacity(0.4))
                    .child(slider),
            )
            .into_any_element()
    }

    /// Inside the padding and the border of the panel.
    fn row_width(&self) -> f32 {
        self.panel_width() - PAD * 2.0 - 2.0
    }

    fn panel_width(&self) -> f32 {
        if self.width() < NARROW {
            NARROW_PANEL_W
        } else {
            PANEL_W
        }
    }

    /// A floating surface beside the board that keeps its clicks and wheel to itself.
    pub(super) fn surface_box(&self, id: &'static str, width: f32) -> Stateful<Div> {
        let c = self.theme().colors;
        #[cfg(test)]
        self.drawn.borrow_mut().push(id.into());
        div()
            .id(id)
            .debug_selector(move || id.into())
            .occlude()
            .flex_none()
            .w(px(width))
            .max_h_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(7.0))
            .p(px(PAD))
            .rounded(px(13.0))
            .bg(c.surface_2)
            .border_1()
            .border_color(c.surface_3)
            .shadow_md()
    }

    /// The tools on top, the panel and its picker under them, and room for the zoom below.
    pub(crate) fn chrome(&mut self, cx: &mut Context<Self>) -> AnyElement {
        #[cfg(test)]
        self.drawn.borrow_mut().clear();
        let props = self.properties();
        if props.is_none() {
            self.flyout = None;
        }
        let toolbar = self.toolbar(cx);
        let flyout = props.as_ref().and_then(|p| self.flyout_panel(p, cx));
        // Too narrow for both side by side: the picker takes the panel's place.
        let replaced = flyout.is_some() && self.width() < self.panel_width() + FLYOUT_W + 40.0;
        let panel = props.filter(|_| !replaced).map(|props| {
            let sections = self.sections(&props, cx);
            self.surface_box("canvas-panel", self.panel_width())
                .track_scroll(&self.panel_scroll)
                .children(sections)
        });
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .pt(px(8.0))
            .pb(px(BOTTOM))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(toolbar)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .px(px(10.0))
                    .flex()
                    .items_start()
                    .gap(px(8.0))
                    .children(panel)
                    .children(flyout),
            )
            .into_any_element()
    }
}

pub(super) fn color_choice(flyout: Flyout, hex: &str) -> Choice {
    match flyout {
        Flyout::Stroke => Choice::Stroke(hex.into()),
        _ => Choice::Background(hex.into()),
    }
}
