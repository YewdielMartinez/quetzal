//! Custom 34 px title bar, as Dronte's: logo, name, drag area, buttons and window controls.

use gpui::{
    div, img, prelude::*, px, rgb, ClickEvent, Context, Div, ImageSource, IntoElement, Resource,
    Stateful, Window, WindowControlArea,
};
use mk_icons::{icon, Icon, Rotation};
use mk_theme::{Theme, CLOSE_HOVER, CLOSE_PRESS, ON_CLOSE};
use mk_ui::IconButton;

use super::frame;
use crate::app::{blocked, PaletteKind, Panel, QuetzalApp};
use crate::icons;

const TITLEBAR_H: f32 = 34.0;
/// Top strip left outside the drag hitbox so Windows can still resize the window.
const RESIZE_TOP_PX: f32 = 4.0;
const CTL_W: f32 = 40.0;

fn control(theme: &Theme, id: &'static str, area: WindowControlArea, name: Icon) -> Stateful<Div> {
    let c = theme.colors;
    let close = area == WindowControlArea::Close;
    div()
        .id(id)
        .group(id)
        .occlude()
        .window_control_area(area)
        .w(px(CTL_W))
        .h(px(TITLEBAR_H))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .hover(move |s| {
            if close {
                s.bg(rgb(CLOSE_HOVER))
            } else {
                s.bg(c.surface_2)
            }
        })
        .active(move |s| {
            if close {
                s.bg(rgb(CLOSE_PRESS))
            } else {
                s.bg(c.surface_3)
            }
        })
        .child(icon(name, 10.0, c.muted).group_hover(id, move |s| {
            if close {
                s.text_color(rgb(ON_CLOSE))
            } else {
                s.text_color(c.text)
            }
        }))
}

/// A panel's switch in the title bar. It looks pressed while the panel shows; when the panel
/// cannot show, it is disabled and its tooltip says why.
#[allow(clippy::too_many_arguments)]
fn panel_button(
    cx: &mut Context<QuetzalApp>,
    theme: &Theme,
    id: &'static str,
    panel: Panel,
    shown: bool,
    blocked: Option<&'static str>,
    tooltip: &'static str,
    rotation: Rotation,
) -> IconButton {
    IconButton::new(id, theme, Icon::SidebarLeft)
        .size(28.0)
        .icon_size(15.0)
        .rotate(rotation)
        .active(shown)
        .disabled(blocked.is_some())
        .tooltip(blocked.unwrap_or(tooltip))
        .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
            app.toggle_panel(panel, window, cx);
        }))
}

impl QuetzalApp {
    pub(super) fn render_titlebar(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = self.theme;
        let chrome = frame::chrome(&theme, self.settings.frame);
        let search = IconButton::new("title-search", &theme, Icon::Search)
            .size(28.0)
            .icon_size(15.0)
            .tooltip("Buscar (Ctrl+Shift+F)")
            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                app.open_palette(PaletteKind::Search, window, cx);
            }));
        let width = f32::from(window.viewport_size().width);
        let settings_open = self.settings_view.is_some();
        let full = self.graph_open || self.tasks.open || self.plans_open || self.canvas.open;
        let vault_shown = self.sidebar_shown(width);
        let vault = panel_button(
            cx,
            &theme,
            "title-vault",
            Panel::Sidebar,
            vault_shown,
            blocked(Panel::Sidebar, width, full, settings_open),
            if vault_shown {
                "Ocultar bóveda (Ctrl+B)"
            } else {
                "Mostrar bóveda (Ctrl+B)"
            },
            Rotation::None,
        );
        let info_shown = self.inspector_shown(width);
        let info = panel_button(
            cx,
            &theme,
            "title-info",
            Panel::Inspector,
            info_shown,
            blocked(Panel::Inspector, width, full, settings_open),
            if info_shown {
                "Ocultar información (Ctrl+Alt+B)"
            } else {
                "Mostrar información (Ctrl+Alt+B)"
            },
            Rotation::Deg180,
        );
        let maximize = if window.is_maximized() {
            Icon::Restore
        } else {
            Icon::Maximize
        };
        let bar = div()
            .h_full()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.0))
            .pl(px(10.0))
            .when(icons::LOGO.is_some(), |d| {
                d.child(
                    img(ImageSource::Resource(Resource::Embedded(
                        icons::LOGO_PATH.into(),
                    )))
                    .size(px(18.0))
                    .flex_none(),
                )
            })
            .child(
                div()
                    .flex_none()
                    .line_height(px(18.0))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Quetzal"),
            )
            .child(vault)
            .child(div().flex_1().min_w_0())
            .child(info)
            .child(search)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_row()
                    .child(control(
                        &theme,
                        "ctl-min",
                        WindowControlArea::Min,
                        Icon::Minimize,
                    ))
                    .child(control(&theme, "ctl-max", WindowControlArea::Max, maximize))
                    .child(control(
                        &theme,
                        "ctl-close",
                        WindowControlArea::Close,
                        Icon::Close,
                    )),
            );
        div()
            .relative()
            .h(px(TITLEBAR_H))
            .w_full()
            .flex_none()
            .bg(chrome.frame)
            .when_some(chrome.line, |d, color| d.border_b_1().border_color(color))
            .child(
                div()
                    .id("titlebar-drag")
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(RESIZE_TOP_PX))
                    .bottom_0()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(bar)
    }
}
