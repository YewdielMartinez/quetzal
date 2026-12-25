//! The top and bottom of the sidebar: the places of the app and the settings.

use gpui::{
    div, prelude::*, px, AnyElement, ClickEvent, Context, FontWeight, IntoElement, Stateful,
};
use mk_icons::{icon, Icon};
use mk_theme::Theme;

use crate::app::{Nav, QuetzalApp, Section};
use crate::icons::{self, AppIcon};

const ROW_H: f32 = 30.0;

fn row(
    theme: &Theme,
    id: &'static str,
    glyph: AnyElement,
    label: &'static str,
    current: bool,
) -> Stateful<gpui::Div> {
    let c = theme.colors;
    div()
        .id(id)
        .debug_selector(move || id.into())
        .flex_none()
        .w_full()
        .h(px(ROW_H))
        .px(px(8.0))
        .flex()
        .items_center()
        .gap(px(10.0))
        .rounded(px(10.0))
        .cursor_pointer()
        .when(current, |d| {
            d.bg(c.surface_3).font_weight(FontWeight::SEMIBOLD)
        })
        .when(!current, |d| d.hover(move |s| s.bg(c.surface_2)))
        .child(div().flex_none().child(glyph))
        .child(div().flex_1().min_w_0().truncate().child(label))
}

impl QuetzalApp {
    pub(super) fn sidebar_nav(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let c = theme.colors;
        let current = self.current_nav();
        div()
            .flex_none()
            .px(px(6.0))
            .pt(px(2.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .children(Nav::ALL.into_iter().map(|nav| {
                let (id, label, which) = match nav {
                    Nav::Notes => ("nav-notes", "Notas", AppIcon::Note),
                    Nav::Tasks => ("nav-tasks", "Tareas", AppIcon::Task),
                    Nav::Plans => ("nav-plans", "Planes", AppIcon::Plan),
                    Nav::Canvases => ("nav-canvases", "Pizarras", AppIcon::Canvas),
                    Nav::Graph => ("nav-graph", "Grafo", AppIcon::Graph),
                };
                let on = nav == current;
                let tint = if on { c.accent } else { c.muted };
                let glyph = icons::icon(which, 15.0, tint).into_any_element();
                row(&theme, id, glyph, label, on).on_click(
                    cx.listener(move |app, _: &ClickEvent, window, cx| app.go_to(nav, window, cx)),
                )
            }))
            .into_any_element()
    }

    pub(super) fn sidebar_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let glyph = icon(Icon::Settings, 15.0, theme.colors.muted).into_any_element();
        div()
            .flex_none()
            .px(px(6.0))
            .py(px(6.0))
            .child(
                row(&theme, "nav-settings", glyph, "Ajustes", false).on_click(cx.listener(
                    |app, _: &ClickEvent, window, cx| {
                        app.open_settings(Section::default(), window, cx);
                    },
                )),
            )
            .into_any_element()
    }
}
