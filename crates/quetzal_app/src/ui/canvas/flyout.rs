//! What opens beside the properties panel: the colour picker (Excalidraw's palette with its
//! shades, any colour, and its hex) and the arrowheads.

use eco_canvas::Head;
use gpui::{
    div, prelude::*, px, AnyElement, ClickEvent, Context, Div, ElementId, Rgba, SharedString,
    Stateful,
};
use mk_ui::{
    hsva_to_rgba, rgba_to_hsva, ColorArea, ColorChannel, ColorField, ColorSlider, Hsva, Tooltip,
};

use super::properties::{color_choice, BACKGROUNDS, STROKES};
use crate::canvas::colors;
use crate::canvas::props::{Choice, Props, Shown};
use crate::canvas::{CanvasView, Flyout};
use crate::icons::{self, AppIcon};

pub(super) const FLYOUT_W: f32 = 210.0;
const INNER: f32 = FLYOUT_W - 20.0;
const SWATCH: f32 = 22.0;

/// Excalidraw's palette (open colour): name and five shades.
const PALETTE: [(&str, [&str; 5]); 13] = [
    (
        "Gris",
        ["#f8f9fa", "#e9ecef", "#ced4da", "#868e96", "#343a40"],
    ),
    (
        "Bronce",
        ["#f8f1ee", "#eaddd7", "#d2bab0", "#a18072", "#846358"],
    ),
    (
        "Rojo",
        ["#fff5f5", "#ffc9c9", "#ff8787", "#fa5252", "#e03131"],
    ),
    (
        "Rosa",
        ["#fff0f6", "#fcc2d7", "#f783ac", "#e64980", "#c2255c"],
    ),
    (
        "Uva",
        ["#f8f0fc", "#eebefa", "#da77f2", "#be4bdb", "#9c36b5"],
    ),
    (
        "Violeta",
        ["#f3f0ff", "#d0bfff", "#9775fa", "#7950f2", "#6741d9"],
    ),
    (
        "Azul",
        ["#e7f5ff", "#a5d8ff", "#4dabf7", "#228be6", "#1971c2"],
    ),
    (
        "Cian",
        ["#e3fafc", "#99e9f2", "#3bc9db", "#15aabf", "#0c8599"],
    ),
    (
        "Turquesa",
        ["#e6fcf5", "#96f2d7", "#38d9a9", "#12b886", "#099268"],
    ),
    (
        "Verde",
        ["#ebfbee", "#b2f2bb", "#69db7c", "#40c057", "#2f9e44"],
    ),
    (
        "Amarillo",
        ["#fff9db", "#ffec99", "#ffd43b", "#fab005", "#f08c00"],
    ),
    (
        "Naranja",
        ["#fff4e6", "#ffd8a8", "#ffa94d", "#fd7e14", "#e8590c"],
    ),
    (
        "Negro y blanco",
        ["#ffffff", "#ced4da", "#868e96", "#343a40", "#1e1e1e"],
    ),
];

/// The icon and name of an arrowhead.
pub(super) fn head_icon(head: Head) -> (AppIcon, &'static str) {
    match head {
        Head::None => (AppIcon::HeadNone, "Sin punta"),
        Head::Arrow => (AppIcon::HeadArrow, "Flecha"),
        Head::Bar => (AppIcon::HeadBar, "Barra"),
        Head::Dot => (AppIcon::HeadDot, "Punto"),
        Head::Circle => (AppIcon::HeadCircle, "Círculo"),
        Head::CircleOutline => (AppIcon::HeadCircleOutline, "Círculo hueco"),
        Head::Triangle => (AppIcon::HeadTriangle, "Triángulo"),
        Head::TriangleOutline => (AppIcon::HeadTriangleOutline, "Triángulo hueco"),
        Head::Diamond => (AppIcon::HeadDiamond, "Rombo"),
        Head::DiamondOutline => (AppIcon::HeadDiamondOutline, "Rombo hueco"),
        Head::CrowfootOne => (AppIcon::HeadCrowfootOne, "Pata de gallo: uno"),
        Head::CrowfootMany => (AppIcon::HeadCrowfootMany, "Pata de gallo: muchos"),
        Head::CrowfootOneOrMany => (
            AppIcon::HeadCrowfootOneOrMany,
            "Pata de gallo: uno o muchos",
        ),
    }
}

// `Dot` is read from old files and drawn as a circle: not offered.
const HEADS: [Head; 12] = [
    Head::None,
    Head::Arrow,
    Head::Bar,
    Head::Circle,
    Head::CircleOutline,
    Head::Triangle,
    Head::TriangleOutline,
    Head::Diamond,
    Head::DiamondOutline,
    Head::CrowfootOne,
    Head::CrowfootMany,
    Head::CrowfootOneOrMany,
];

fn hex_of(color: Rgba) -> String {
    let part = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}",
        part(color.r),
        part(color.g),
        part(color.b)
    )
}

fn rgba_of(hex: &str) -> Option<Rgba> {
    colors::parse(hex).map(|[r, g, b, a]| Rgba { r, g, b, a })
}

fn value_of(flyout: Flyout, props: &Props) -> &Shown<String> {
    match flyout {
        Flyout::Stroke => &props.stroke,
        _ => &props.background,
    }
}

impl CanvasView {
    /// Opens a picker, or closes the one that is open.
    pub(crate) fn open_flyout(&mut self, flyout: Flyout, cx: &mut Context<Self>) {
        if self.flyout == Some(flyout) {
            self.flyout = None;
        } else {
            self.flyout = Some(flyout);
            let color = self
                .properties()
                .and_then(|p| value_of(flyout, &p).value().cloned())
                .and_then(|hex| rgba_of(&hex))
                .filter(|c| c.a > 0.0)
                .unwrap_or(Rgba {
                    r: 0.098,
                    g: 0.443,
                    b: 0.761,
                    a: 1.0,
                });
            self.picker = rgba_to_hsva(color);
        }
        cx.notify();
    }

    /// A square of a colour of the file, as this theme shows it.
    pub(super) fn swatch(
        &self,
        id: impl Into<SharedString>,
        hex: &str,
        name: impl Into<SharedString>,
        chosen: bool,
    ) -> Stateful<Div> {
        let theme = self.theme();
        let c = theme.colors;
        let id: SharedString = id.into();
        let selector = id.clone();
        let shown = self.palette().resolve(hex, 100.0);
        let inner =
            div()
                .size(px(SWATCH - 6.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(c.outline_soft)
                .map(|d| match shown {
                    Some(color) => d.bg(color),
                    // Transparent: a little checkerboard.
                    None => d.overflow_hidden().flex().flex_wrap().children(
                        [true, false, false, true].map(|dark| {
                            div()
                                .size(px((SWATCH - 8.0) / 2.0))
                                .when(dark, |d| d.bg(c.surface_3))
                        }),
                    ),
                });
        div()
            .id(ElementId::from(id))
            .debug_selector(move || selector.to_string())
            .flex_none()
            .size(px(SWATCH + 4.0))
            .rounded(px(8.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .when(chosen, |d| d.border_2().border_color(c.accent))
            .hover(move |s| s.bg(c.surface_3))
            .tooltip(Tooltip::text(&theme, name.into()))
            .child(inner)
    }

    fn color_swatch(
        &self,
        id: String,
        hex: &'static str,
        name: String,
        chosen: bool,
        flyout: Flyout,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.swatch(id, hex, name, chosen)
            .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                window.focus(&view.focus);
                if let Some(color) = rgba_of(hex) {
                    view.picker = rgba_to_hsva(color);
                }
                view.choose(color_choice(flyout, hex), window, cx);
            }))
            .into_any_element()
    }

    fn color_picker(
        &self,
        flyout: Flyout,
        props: &Props,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = self.theme();
        let current = value_of(flyout, props).value().cloned();
        let is = |hex: &str| {
            current
                .as_deref()
                .is_some_and(|v| v.eq_ignore_ascii_case(hex))
        };
        let caption = |text: &'static str| {
            div()
                .text_size(px(10.5))
                .text_color(theme.colors.muted)
                .child(text)
                .into_any_element()
        };
        // The hue the current colour belongs to; else the one of the picker.
        let family = PALETTE
            .iter()
            .position(|(_, shades)| shades.iter().any(|s| is(s)))
            .unwrap_or(6);
        let mut hues: Vec<AnyElement> = PALETTE
            .iter()
            .enumerate()
            .map(|(i, (name, shades))| {
                let shade = if flyout == Flyout::Stroke { 4 } else { 1 };
                let chosen = shades.iter().any(|s| is(s));
                let id = format!("hue-{i}");
                self.color_swatch(id, shades[shade], (*name).into(), chosen, flyout, cx)
            })
            .collect();
        let quick = match flyout {
            Flyout::Stroke => STROKES[0],
            _ => BACKGROUNDS[0],
        };
        let id = "hue-none".to_string();
        hues.push(self.color_swatch(id, quick.0, quick.1.into(), is(quick.0), flyout, cx));
        let (name, shades) = PALETTE[family];
        let shades: Vec<AnyElement> = shades
            .into_iter()
            .enumerate()
            .map(|(i, hex)| {
                let label = format!("{name} {}", i + 1);
                self.color_swatch(format!("shade-{i}"), hex, label, is(hex), flyout, cx)
            })
            .collect();
        let row = |cells: Vec<AnyElement>| {
            div()
                .flex()
                .flex_wrap()
                .w(px(INNER))
                .children(cells)
                .into_any_element()
        };

        // Dragging changes one colour in many moves: one undo step.
        let changed = |weak: gpui::WeakEntity<Self>| {
            move |hsva: Hsva, window: &mut gpui::Window, cx: &mut gpui::App| {
                // A failed update means the window is gone.
                let _ = weak.update(cx, |view, cx| {
                    view.picker = hsva;
                    let hex = hex_of(hsva_to_rgba(hsva));
                    view.choose(color_choice(flyout, &hex), window, cx);
                    cx.notify();
                });
            }
        };
        let area = ColorArea::new("canvas-color-area", &theme)
            .hsva(self.picker)
            .width(INNER)
            .height(96.0)
            .focusable(false)
            .on_change_hsva(changed(cx.weak_entity()));
        let hue = ColorSlider::new("canvas-color-hue", &theme)
            .channel(ColorChannel::Hue)
            .hsva(self.picker)
            .width(INNER)
            .show_value(false)
            .focusable(false)
            .on_change_hsva(changed(cx.weak_entity()));
        let weak = cx.weak_entity();
        let shown = current
            .as_deref()
            .and_then(rgba_of)
            .filter(|c| c.a > 0.0)
            .unwrap_or_else(|| hsva_to_rgba(self.picker));
        let hex = ColorField::new("canvas-color-hex", &theme)
            .color(shown)
            .width(INNER)
            .on_change(move |color, window, cx| {
                // A failed update means the window is gone.
                let _ = weak.update(cx, |view, cx| {
                    view.picker = rgba_to_hsva(color);
                    view.choose(color_choice(flyout, &hex_of(color)), window, cx);
                });
            });
        vec![
            caption("Colores"),
            row(hues),
            caption("Tonos"),
            row(shades),
            div()
                .debug_selector(|| "canvas-color-area".into())
                .flex_none()
                // The handle may reach over the edge of the area.
                .mt(px(6.0))
                .child(area)
                .into_any_element(),
            div().flex_none().child(hue).into_any_element(),
            div()
                .debug_selector(|| "canvas-color-hex".into())
                .flex_none()
                .child(hex)
                .into_any_element(),
        ]
    }

    fn head_picker(
        &self,
        flyout: Flyout,
        props: &Props,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let c = self.theme().colors;
        let value = if flyout == Flyout::StartHead {
            &props.start_head
        } else {
            &props.end_head
        };
        let cells = HEADS.into_iter().map(|head| {
            let (icon, name) = head_icon(head);
            let chosen = value.is(&head);
            let id = format!("head-{}", head.as_str());
            let selector = id.clone();
            div()
                .id(ElementId::from(SharedString::from(id)))
                .debug_selector(move || selector)
                .size(px(31.0))
                .rounded(px(8.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(chosen, |d| d.bg(c.surface_3))
                .hover(move |s| s.bg(c.surface_3))
                .tooltip(Tooltip::text(&self.theme(), name))
                .child(icons::icon(
                    icon,
                    16.0,
                    if chosen { c.accent } else { c.text },
                ))
                .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                    window.focus(&view.focus);
                    view.flyout = None;
                    let choice = if flyout == Flyout::StartHead {
                        Choice::StartHead(head)
                    } else {
                        Choice::EndHead(head)
                    };
                    view.choose(choice, window, cx);
                    cx.notify();
                }))
                .into_any_element()
        });
        vec![div()
            .flex()
            .flex_wrap()
            .w(px(INNER))
            .children(cells)
            .into_any_element()]
    }

    pub(super) fn flyout_panel(
        &mut self,
        props: &Props,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let flyout = self.flyout?;
        let applies = match flyout {
            Flyout::Stroke => props.stroke.visible(),
            Flyout::Background => props.background.visible(),
            Flyout::StartHead | Flyout::EndHead => props.arrow.visible(),
        };
        if !applies {
            self.flyout = None;
            return None;
        }
        let content = match flyout {
            Flyout::Stroke | Flyout::Background => self.color_picker(flyout, props, cx),
            _ => self.head_picker(flyout, props, cx),
        };
        Some(
            self.surface_box("canvas-flyout", FLYOUT_W)
                .children(content),
        )
    }
}
