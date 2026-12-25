//! The settings screen: the section list on the left, the section on the right.

mod agents;
mod appearance;
mod editor;
mod kit;
mod more;
mod vault;

use gpui::{div, prelude::*, px, AnyElement, ClickEvent, Context, FontWeight, IntoElement, Window};
use mk_icons::Icon;
use mk_ui::{IconButton, Pill, ScrollArea};

use super::frame;
use crate::app::{QuetzalApp, Section};
use kit::Kit;

const NAV_W: f32 = 208.0;
const CONTENT_W: f32 = 860.0;
/// Narrower windows move the section list on top.
const NARROW: f32 = 720.0;
/// Narrower windows stack each control under its text.
const STACKED: f32 = 900.0;

fn heading(section: Section) -> (&'static str, &'static str, Icon) {
    match section {
        Section::Appearance => (
            "Apariencia",
            "Tema, color de acento, densidad y animaciones.",
            Icon::Appearance,
        ),
        Section::Editor => (
            "Editor",
            "Fuente, medidas, vista y guardado automático.",
            Icon::Edit,
        ),
        Section::Vault => (
            "Bóveda",
            "Dónde viven las notas y qué carpetas se montan.",
            Icon::Folder,
        ),
        Section::Graph => ("Grafo", "Qué se dibuja y con qué fuerzas.", Icon::Map),
        Section::Ecosystem => ("Ecosistema", "Puentes con Selachi y Dronte.", Icon::Link),
        Section::Agents => (
            "Agentes",
            "Conecta Claude Code, Codex u otro cliente MCP.",
            Icon::Agents,
        ),
        Section::Shortcuts => ("Atajos", "Atajos actuales. Solo lectura.", Icon::Keyboard),
        Section::About => ("Acerca de", "Versión y carpetas de datos.", Icon::Info),
    }
}

impl QuetzalApp {
    pub(super) fn render_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(view) = &self.settings_view else {
            return div().into_any_element();
        };
        let (section, scroll) = (view.section, view.scroll.clone());
        let theme = self.theme;
        let c = theme.colors;
        let ty = theme.typography;
        let chrome = frame::chrome(&theme, self.settings.frame);
        let width = f32::from(window.viewport_size().width);
        let narrow = width < NARROW;
        let kit = Kit {
            theme,
            stacked: width < STACKED,
        };
        let blocks = match section {
            Section::Appearance => self.appearance_section(kit, cx),
            Section::Editor => self.editor_section(kit, cx),
            Section::Vault => self.vault_section(kit, cx),
            Section::Graph => self.graph_section(kit, cx),
            Section::Ecosystem => self.ecosystem_section(kit, cx),
            Section::Agents => self.agents_section(kit, cx),
            Section::Shortcuts => self.shortcuts_section(kit),
            Section::About => self.about_section(kit, cx),
        };
        let (title, subtitle, _) = heading(section);
        let header = div()
            .w_full()
            .flex()
            .items_start()
            .gap(px(16.0))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.0))
                    .child(
                        div()
                            .text_size(px(ty.ui_size_xl))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(div().text_color(c.muted).child(subtitle)),
            )
            .child(
                IconButton::new("settings-close", &theme, Icon::Close)
                    .size(30.0)
                    .icon_size(13.0)
                    .tooltip("Cerrar (Esc)")
                    .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                        app.close_settings(window, cx);
                    })),
            );
        let content = ScrollArea::new("settings-scroll", &theme)
            .track_scroll(scroll)
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(
                div().w_full().flex().flex_col().items_center().child(
                    div()
                        .w(px(CONTENT_W))
                        .max_w_full()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(20.0))
                        .px(px(if narrow { 16.0 } else { 32.0 }))
                        .pt(px(if narrow { 12.0 } else { 28.0 }))
                        .pb(px(40.0))
                        .child(header)
                        .children(blocks),
                ),
            );
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .when(narrow, |d| d.flex_col())
            .when(chrome.floating(), |d| {
                d.pr(px(frame::GUTTER))
                    .pb(px(frame::GUTTER))
                    .when(narrow, |d| d.pl(px(frame::GUTTER)))
            })
            .child(self.settings_nav(narrow, section, cx))
            .child(chrome.panel_box().flex_1().min_w_0().child(content))
            .into_any_element()
    }

    fn settings_nav(&self, narrow: bool, current: Section, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let c = theme.colors;
        let line = frame::chrome(&theme, self.settings.frame).line;
        let pills = Section::ALL.into_iter().map(|section| {
            let (label, _, icon) = heading(section);
            let app = cx.weak_entity();
            div().flex().when(!narrow, |d| d.w_full()).child(
                Pill::new(format!("settings-nav-{}", section.slug()), &theme)
                    .icon(icon)
                    .label(label)
                    .full_width(!narrow)
                    .active(section == current)
                    .on_click(move |_, _, cx| {
                        let _ = app.update(cx, |app, cx| app.show_section(section, cx));
                    }),
            )
        });
        if narrow {
            return div()
                .w_full()
                .flex_none()
                .flex()
                .flex_wrap()
                .gap(px(2.0))
                .px(px(12.0))
                .pt(px(8.0))
                .children(pills)
                .into_any_element();
        }
        div()
            .w(px(NAV_W))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .px(px(12.0))
            .py(px(16.0))
            .when_some(line, |d, color| d.border_r_1().border_color(color))
            .child(
                div()
                    .px(px(10.0))
                    .pb(px(10.0))
                    .text_size(px(theme.typography.ui_size_lg))
                    .font_weight(FontWeight::MEDIUM)
                    .child("Configuración"),
            )
            .children(pills)
            .child(div().flex_1())
            .child(
                div()
                    .px(px(10.0))
                    .text_size(px(theme.typography.ui_size_xs))
                    .text_color(c.muted)
                    .child("Los cambios se guardan solos."),
            )
            .into_any_element()
    }
}
