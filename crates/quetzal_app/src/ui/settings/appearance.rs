//! Theme, palette, accent, density, motion and icon style.

use gpui::{div, prelude::*, px, rgb, AnyElement, ClickEvent, Context, IntoElement};
use mk_theme::palette::{Palette, PaletteId};
use mk_ui::{Button, ButtonSize, SegmentedControl, SwatchRow, ThemePicker};

use super::kit::{pref, Kit};
use crate::app::{Effect, QuetzalApp};
use crate::settings::{Density, FrameStyle, IconStyle, Motion};

/// The swatches Selachi and Dronte offer.
const ACCENTS: [u32; 8] = [
    0x00AAFF, 0x4FC9D6, 0x7FCB8F, 0xE0B96A, 0xFF9AA2, 0xE8707B, 0xBC8CE8, 0xECEEF2,
];
const THEMES: [&str; 4] = ["", "dark", "light", "oled"];
const MOTIONS: [Motion; 3] = [Motion::System, Motion::On, Motion::Reduced];

impl QuetzalApp {
    pub(super) fn appearance_section(
        &mut self,
        kit: Kit,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = kit.theme;
        let settings = &self.settings;

        let mode = SegmentedControl::new(
            "settings-theme",
            &theme,
            ["Sistema", "Oscuro", "Claro", "OLED"],
        )
        .selected(
            THEMES
                .iter()
                .position(|t| *t == settings.theme)
                .unwrap_or(0),
        )
        .on_change(pref(cx, Effect::Theme, |s, ix: usize| {
            s.theme = THEMES[ix.min(3)].into();
        }));

        let choose = pref(cx, Effect::Theme, |s, slug: &'static str| {
            s.palette = slug.into();
        });
        let base = {
            let app = cx.weak_entity();
            Button::tonal("settings-palette-base", &theme, "Diseño base")
                .size(ButtonSize::Sm)
                .on_click(move |_: &ClickEvent, window, cx| {
                    let _ = app.update(cx, |app, cx| {
                        app.change_settings(Effect::Theme, window, cx, |s| s.palette.clear());
                    });
                })
        };
        let palettes = ThemePicker::new("settings-palette", &theme)
            .selected_opt(Palette::by_slug(&settings.palette).map(|p| p.id))
            .on_select(move |id: PaletteId, window, cx| choose(id.palette().slug, window, cx));

        let swatches = SwatchRow::new("settings-accent", &theme, ACCENTS.map(rgb))
            .selected(
                mk_theme::parse_hex(&settings.accent)
                    .and_then(|hex| ACCENTS.iter().position(|a| *a == hex)),
            )
            .on_select(pref(cx, Effect::Theme, |s, ix: usize| {
                s.accent = format!("#{:06X}", ACCENTS[ix.min(ACCENTS.len() - 1)]);
            }));
        let clear_accent = {
            let app = cx.weak_entity();
            Button::ghost("settings-accent-theme", &theme, "El del tema")
                .size(ButtonSize::Sm)
                .on_click(move |_: &ClickEvent, window, cx| {
                    let _ = app.update(cx, |app, cx| {
                        app.change_settings(Effect::Theme, window, cx, |s| s.accent.clear());
                    });
                })
        };

        let density = SegmentedControl::new("settings-density", &theme, ["Compacta", "Normal"])
            .selected(usize::from(settings.density == Density::Normal))
            .on_change(pref(cx, Effect::Save, |s, ix: usize| {
                s.density = if ix == 0 {
                    Density::Compact
                } else {
                    Density::Normal
                };
            }));
        let motion = SegmentedControl::new(
            "settings-motion",
            &theme,
            ["Sistema", "Activadas", "Reducidas"],
        )
        .selected(
            MOTIONS
                .iter()
                .position(|m| *m == settings.motion)
                .unwrap_or(0),
        )
        .on_change(pref(cx, Effect::Motion, |s, ix: usize| {
            s.motion = MOTIONS[ix.min(2)];
        }));

        let framing = SegmentedControl::new("settings-frame", &theme, ["Paneles", "Plano"])
            .selected(usize::from(settings.frame == FrameStyle::Flat))
            .on_change(pref(cx, Effect::Save, |s, ix: usize| {
                s.frame = if ix == 0 {
                    FrameStyle::Panels
                } else {
                    FrameStyle::Flat
                };
            }));

        let icons = SegmentedControl::new("settings-icons", &theme, ["Pixel", "Línea"])
            .selected(usize::from(settings.icon_style == IconStyle::Stroke))
            .on_change(pref(cx, Effect::Icons, |s, ix: usize| {
                s.icon_style = if ix == 0 {
                    IconStyle::Pixel
                } else {
                    IconStyle::Stroke
                };
            }));

        let plain = |child: gpui::Div| child.px(px(16.0)).py(px(10.0)).into_any_element();
        vec![
            kit.group(
                "Tema",
                vec![
                    kit.row(
                        "Modo",
                        "«Sistema» sigue el modo claro u oscuro de Windows.",
                        mode,
                    ),
                    kit.row(
                        "Paleta",
                        "Colores de motion-kit, o el diseño base del ecosistema.",
                        base,
                    ),
                    plain(div().w_full().child(palettes)),
                    kit.row(
                        "Color de acento",
                        "Cursor, foco, selección y botones principales.",
                        clear_accent,
                    ),
                    plain(div().w_full().flex().flex_wrap().child(swatches)),
                ],
            ),
            kit.group(
                "Interfaz",
                vec![
                    kit.row(
                        "Marco",
                        "«Paneles» separa las zonas en tarjetas; «Plano», con líneas finas.",
                        framing,
                    ),
                    kit.row(
                        "Densidad",
                        "«Compacta» junta las filas del árbol y las pestañas.",
                        density,
                    ),
                    kit.row(
                        "Animaciones",
                        "«Sistema» sigue «Mostrar animaciones» de Windows.",
                        motion,
                    ),
                    kit.row(
                        "Estilo de iconos",
                        "«Pixel» dibuja los iconos con píxeles; «Línea», con trazos finos.",
                        icons,
                    ),
                ],
            ),
        ]
    }
}
