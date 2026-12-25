//! The graph, ecosystem, shortcuts and about sections.

use gpui::{
    div, img, prelude::*, px, AnyElement, ClickEvent, Context, FontWeight, ImageSource,
    IntoElement, Resource, SharedString,
};
use mk_ui::{Button, ButtonSize, Slider, Toggle};

use super::kit::{abbreviate, pref, Kit};
use crate::app::{Effect, QuetzalApp, CANVAS_SHORTCUTS, SHORTCUTS};
use crate::icons;
use crate::settings::{GraphPrefs, LABEL_SIZE, LINK_DISTANCE, REPULSION};

impl QuetzalApp {
    pub(super) fn graph_section(&mut self, kit: Kit, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = kit.theme;
        let graph = self.settings.graph.clone();
        let defaults = GraphPrefs::default();
        let slider =
            |id: &'static str, value: u32, default: u32, (lo, hi): (u32, u32), step: f32| {
                Slider::new(id, &theme)
                    .range(lo as f32, hi as f32)
                    .step(step)
                    .default_value(default as f32)
                    .value(value as f32)
                    .width(200.0)
            };
        let toggle = |id: &'static str, on: bool| Toggle::new(id, &theme).on(on);

        let tags =
            toggle("settings-graph-tags", graph.tags)
                .on_change(pref(cx, Effect::Save, |s, on| s.graph.tags = on));
        let attachments = toggle("settings-graph-attachments", graph.attachments).on_change(pref(
            cx,
            Effect::Save,
            |s, on| s.graph.attachments = on,
        ));
        let orphans = toggle("settings-graph-orphans", graph.orphans).on_change(pref(
            cx,
            Effect::Save,
            |s, on| s.graph.orphans = on,
        ));
        let labels = slider(
            "settings-graph-labels",
            graph.label_size,
            defaults.label_size,
            LABEL_SIZE,
            1.0,
        )
        .on_change(pref(cx, Effect::Save, |s, v: f32| {
            s.graph.label_size = v.round() as u32;
        }));
        let repulsion = slider(
            "settings-graph-repulsion",
            graph.repulsion,
            defaults.repulsion,
            REPULSION,
            10.0,
        )
        .on_change(pref(cx, Effect::Save, |s, v: f32| {
            s.graph.repulsion = v.round() as u32;
        }));
        let distance = slider(
            "settings-graph-distance",
            graph.link_distance,
            defaults.link_distance,
            LINK_DISTANCE,
            5.0,
        )
        .on_change(pref(cx, Effect::Save, |s, v: f32| {
            s.graph.link_distance = v.round() as u32;
        }));

        vec![
            kit.group(
                "Contenido",
                vec![
                    kit.row("Mostrar etiquetas (#tags)", "", tags),
                    kit.row("Mostrar adjuntos", "", attachments),
                    kit.row("Mostrar huérfanos", "Notas sin ningún enlace.", orphans),
                ],
            ),
            kit.group(
                "Disposición",
                vec![
                    kit.row(
                        "Tamaño de los nombres",
                        "",
                        kit.with_value(labels, format!("{} px", graph.label_size)),
                    ),
                    kit.row(
                        "Fuerza de repulsión",
                        "Cuánto se separan los nodos.",
                        kit.with_value(repulsion, graph.repulsion.to_string()),
                    ),
                    kit.row(
                        "Longitud de enlace",
                        "Distancia que busca cada enlace.",
                        kit.with_value(distance, graph.link_distance.to_string()),
                    ),
                ],
            ),
        ]
    }

    pub(super) fn ecosystem_section(
        &mut self,
        kit: Kit,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = kit.theme;
        let prefs = self.settings.ecosystem.clone();
        let selachi = Toggle::new("settings-bridge-selachi", &theme)
            .on(prefs.bridge_selachi)
            .on_change(pref(cx, Effect::Save, |s, on| {
                s.ecosystem.bridge_selachi = on;
            }));
        let dronte = Toggle::new("settings-bridge-dronte", &theme)
            .on(prefs.bridge_dronte)
            .on_change(pref(cx, Effect::Save, |s, on| {
                s.ecosystem.bridge_dronte = on;
            }));
        let memory = Toggle::new("settings-memory", &theme)
            .on(prefs.highlight_memory)
            .on_change(pref(cx, Effect::Save, |s, on| {
                s.ecosystem.highlight_memory = on;
            }));
        vec![
            kit.group(
                "Puentes",
                vec![
                    kit.row(
                        "Selachi",
                        "Abrir enlaces selachi:// y enviar notas al compositor.",
                        selachi,
                    ),
                    kit.row("Dronte", "Abrir enlaces dronte:// en Dronte.", dronte),
                ],
            ),
            kit.group(
                "Memoria",
                vec![kit.row(
                    "Resaltar notas de memoria",
                    "Las notas con «type: memory» destacan en el árbol y en el grafo.",
                    memory,
                )],
            ),
        ]
    }

    pub(super) fn shortcuts_section(&mut self, kit: Kit) -> Vec<AnyElement> {
        let rows = SHORTCUTS
            .iter()
            .map(|(name, keys)| kit.row(*name, "", kit.keys(keys)))
            .collect();
        let board = CANVAS_SHORTCUTS
            .iter()
            .map(|(name, keys)| kit.row(*name, "", kit.keys(keys)))
            .collect();
        vec![kit.group("", rows), kit.group("Pizarra", board)]
    }

    pub(super) fn about_section(&mut self, kit: Kit, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = kit.theme;
        let c = theme.colors;
        let home = dirs::home_dir();
        let logo = icons::LOGO.map(|_| {
            img(ImageSource::Resource(Resource::Embedded(
                icons::LOGO_PATH.into(),
            )))
            .size(px(48.0))
            .flex_none()
        });
        let hero = div()
            .px(px(16.0))
            .py(px(12.0))
            .flex()
            .items_center()
            .gap(px(14.0))
            .children(logo)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .text_size(px(theme.typography.ui_size_lg))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Quetzal"),
                    )
                    .child(
                        div()
                            .text_color(c.muted)
                            .child("Las notas del ecosistema, junto a Selachi y Dronte."),
                    ),
            )
            .child(kit.value(SharedString::from(concat!("v", env!("CARGO_PKG_VERSION")))))
            .into_any_element();
        let data_dir = self.data_dir.clone();
        let open = Button::tonal("settings-open-data", &theme, "Abrir")
            .size(ButtonSize::Sm)
            .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                cx.open_with_system(&data_dir);
            }));
        let data = div()
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(kit.path(abbreviate(&self.data_dir, home.as_deref())))
            .child(open);
        vec![
            kit.group("", vec![hero]),
            kit.group(
                "Datos locales",
                vec![
                    kit.row("Carpeta de datos", "Aquí está settings.json.", data),
                    kit.row(
                        "Bóveda",
                        "",
                        kit.path(abbreviate(&self.vault_dir, home.as_deref())),
                    ),
                ],
            ),
        ]
    }
}
