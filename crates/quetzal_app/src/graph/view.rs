//! Toolbar, canvas and legend.

use gpui::{
    canvas, div, prelude::*, px, AnyElement, ClickEvent, Context, CursorStyle, DispatchPhase,
    HitboxBehavior, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Render,
    ScrollWheelEvent, SharedString, Stateful, Window,
};
use mk_icons::Icon;
use mk_ui::{SegmentedControl, Tooltip};
use quetzal_graph::NodeKind;

use super::model::{Mode, DEPTHS};
use super::{paint, GraphEvent, GraphView, Pref};
use crate::icons::{self, AppIcon};

const TOOLBAR_H: f32 = 44.0;

fn kind_name(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Note => "Notas",
        NodeKind::Memory => "Memoria",
        NodeKind::Project => "Proyectos",
        NodeKind::Table => "Tablas",
        NodeKind::Chat => "Chats",
        NodeKind::Tag => "Etiquetas",
        NodeKind::Attachment => "Adjuntos",
        NodeKind::Task => "Tareas",
        NodeKind::Plan => "Planes",
        NodeKind::Document => "Documentos",
        NodeKind::Board => "Pizarras",
    }
}

impl GraphView {
    /// A small switch of the toolbar and the legend.
    fn pill(&self, id: impl Into<gpui::ElementId>, on: bool) -> Stateful<gpui::Div> {
        let c = self.theme.colors;
        div()
            .id(id)
            .flex_none()
            .h(px(24.0))
            .px(px(9.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .rounded(px(12.0))
            .cursor_pointer()
            .text_size(px(self.theme.typography.ui_size_sm))
            .text_color(if on { c.text } else { c.outline })
            .when(on, |d| d.bg(c.surface_3))
            .hover(move |s| s.bg(c.surface_4))
    }

    fn render_toolbar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let c = theme.colors;
        let view = cx.weak_entity();
        let mode = SegmentedControl::new("graph-mode", &theme, ["Global", "Local"])
            .compact(true)
            .selected(usize::from(self.choices.mode == Mode::Local))
            .on_change(move |index, _, cx| {
                let mode = if index == 0 {
                    Mode::Global
                } else {
                    Mode::Local
                };
                // A failed update means the window is gone.
                let _ = view.update(cx, |view, cx| view.set_mode(mode, cx));
            });
        let view = cx.weak_entity();
        let depth = (self.choices.mode == Mode::Local).then(|| {
            SegmentedControl::new("graph-depth", &theme, DEPTHS.map(|d| d.to_string()))
                .compact(true)
                .selected(
                    DEPTHS
                        .iter()
                        .position(|&d| d == self.choices.depth)
                        .unwrap_or(0),
                )
                .on_change(move |index, _, cx| {
                    let _ = view.update(cx, |view, cx| {
                        view.choices.depth = DEPTHS[index.min(DEPTHS.len() - 1)];
                        view.changed(cx);
                    });
                })
        });
        let search = div()
            .w(px(190.0))
            .flex_shrink()
            .min_w(px(110.0))
            .h(px(28.0))
            .px(px(8.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .rounded(px(8.0))
            .bg(c.surface_2)
            .child(mk_icons::icon(Icon::Search, 13.0, c.muted))
            .child(div().flex_1().min_w_0().child(self.search.clone()));
        let orphans = self
            .pill("graph-orphans", self.prefs.orphans)
            .tooltip(Tooltip::text(&theme, "Mostrar notas sin enlaces"))
            .child("Huérfanos")
            .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                cx.emit(GraphEvent::Toggle(Pref::Orphans));
            }));
        let fit = div()
            .id("graph-fit")
            .flex_none()
            .size(px(28.0))
            .rounded(px(14.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |s| s.bg(c.surface_3))
            .tooltip(Tooltip::text(&theme, "Encuadrar el grafo"))
            .child(icons::icon(AppIcon::FocusNode, 15.0, c.muted))
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.refit(cx)));
        div()
            .flex_none()
            .min_h(px(TOOLBAR_H))
            .w_full()
            .px(px(12.0))
            .py(px(6.0))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(mode)
            .children(depth)
            .child(search)
            .child(div().flex_1())
            .child(self.project.clone())
            .child(orphans)
            .child(fit)
            .into_any_element()
    }

    /// The kinds, with their colour; each one switches its nodes on and off.
    fn render_legend(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let c = theme.colors;
        let mut legend = div()
            .id("graph-legend")
            .occlude()
            .min_w_0()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(2.0))
            .p(px(3.0))
            .rounded(px(15.0))
            .bg(c.surface_2)
            .child(
                div()
                    .px(px(6.0))
                    .child(icons::icon(AppIcon::Filter, 13.0, c.muted)),
            );
        for (index, kind) in NodeKind::ALL.into_iter().enumerate() {
            let on = self.choices.shows(kind, &self.prefs);
            let color = paint::kind_color(&theme, kind, self.highlight_memory);
            // Boards are told by their icon, on the legend as on the graph.
            let dot = div().flex_none();
            let dot = if kind == NodeKind::Board {
                let tint = if on { color } else { c.outline.into() };
                dot.child(icons::icon(AppIcon::Canvas, 11.0, tint))
            } else {
                dot.size(px(8.0))
                    .rounded_full()
                    .border_1()
                    .border_color(color)
                    .when(on && kind != NodeKind::Project, |d| d.bg(color))
                    .when(on && kind == NodeKind::Project, |d| d.border_2())
            };
            legend = legend.child(
                self.pill(("graph-kind", index), on)
                    .when(on, |d| d.bg(gpui::transparent_black()))
                    .child(dot)
                    .child(kind_name(kind))
                    .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| match kind {
                        NodeKind::Tag => cx.emit(GraphEvent::Toggle(Pref::Tags)),
                        NodeKind::Attachment => cx.emit(GraphEvent::Toggle(Pref::Attachments)),
                        NodeKind::Task => cx.emit(GraphEvent::Toggle(Pref::Tasks)),
                        NodeKind::Plan => cx.emit(GraphEvent::Toggle(Pref::Plans)),
                        NodeKind::Document => cx.emit(GraphEvent::Toggle(Pref::Documents)),
                        NodeKind::Board => cx.emit(GraphEvent::Toggle(Pref::Boards)),
                        kind => {
                            if !view.choices.hidden.remove(&kind) {
                                view.choices.hidden.insert(kind);
                            }
                            view.changed(cx);
                        }
                    })),
            );
        }
        legend.into_any_element()
    }

    fn render_canvas(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let entity = cx.entity();
        let painter = entity.clone();
        canvas(
            move |bounds, window, cx| {
                let origin = [f32::from(bounds.origin.x), f32::from(bounds.origin.y)];
                let size = [f32::from(bounds.size.width), f32::from(bounds.size.height)];
                let scene = entity.update(cx, |view, _| view.frame(origin, size, window));
                (scene, window.insert_hitbox(bounds, HitboxBehavior::Normal))
            },
            move |bounds, (scene, hitbox), window, cx| {
                let cursor = {
                    let view = painter.read(cx);
                    match &view.press {
                        Some(press) if press.moved => CursorStyle::ClosedHand,
                        _ if view.hover.is_some() => CursorStyle::PointingHand,
                        _ => CursorStyle::Arrow,
                    }
                };
                window.set_cursor_style(cursor, &hitbox);
                let graph = painter.read(cx).layout().graph.clone();
                let view = painter.read(cx);
                let style = paint::Style {
                    theme: view.theme,
                    highlight_memory: view.highlight_memory,
                    label_size: view.prefs.label_size as f32,
                };
                window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                    paint::draw(&scene, &graph, &style, bounds, window, cx);
                });
                // Window listeners, so a drag goes on outside the canvas.
                let view = painter.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        let over = hitbox.is_hovered(window);
                        view.update(cx, |view, cx| view.mouse_move(event, over, cx));
                    }
                });
                let view = painter.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        view.update(cx, |view, cx| view.mouse_up(event, cx));
                    }
                });
            },
        )
        .size_full()
        .into_any_element()
    }
}

impl Render for GraphView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let c = theme.colors;
        self.step(window);
        let layout = self.layout();
        let nodes = layout.graph.nodes().len();
        let edges = layout.graph.edges().len();
        let message: Option<&str> = if !self.loaded {
            Some("Leyendo el grafo…")
        } else if nodes == 0 {
            Some(match self.choices.mode {
                Mode::Local if self.choices.center(self.current.as_deref()).is_none() => {
                    "Abre una nota para ver su grafo local."
                }
                _ => "No hay nodos con estos filtros.",
            })
        } else if layout.shown.len() != nodes {
            Some("Acomodando…")
        } else {
            None
        };
        let count: SharedString = format!(
            "{nodes} {} · {edges} {}",
            if nodes == 1 { "nodo" } else { "nodos" },
            if edges == 1 { "enlace" } else { "enlaces" }
        )
        .into();
        // What the local graph is about, when it is not the open note.
        let focus = (self.choices.mode == Mode::Local)
            .then(|| self.choices.center(self.current.as_deref()))
            .flatten()
            .and_then(|id| layout.graph.index_of(id))
            .map(|i| SharedString::from(layout.graph.nodes()[i].label.clone()));
        let footer = div()
            .absolute()
            .left(px(12.0))
            .right(px(12.0))
            .bottom(px(10.0))
            .flex()
            .items_end()
            .justify_between()
            .gap(px(12.0))
            .child(self.render_legend(cx))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap(px(2.0))
                    .text_size(px(theme.typography.ui_size_xs))
                    .text_color(c.muted)
                    .children(focus.map(|name| {
                        div()
                            .max_w(px(220.0))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_color(c.text)
                            .child(name)
                    }))
                    .child(count),
            );
        let stage = div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, _, cx| view.mouse_down(event, cx)),
            )
            .on_scroll_wheel(cx.listener(|view, event: &ScrollWheelEvent, _, cx| {
                view.scroll(event, cx);
            }))
            .child(self.render_canvas(cx))
            .children(message.map(|text| {
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(c.muted)
                    .child(text)
            }))
            .child(footer);
        div()
            .flex_1()
            .min_h_0()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_toolbar(cx))
            .child(stage)
    }
}
