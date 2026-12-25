//! "Pizarras": the list, and the header around the board.

use std::ops::Range;

use gpui::{
    div, prelude::*, px, uniform_list, AnyElement, ClickEvent, Context, ExternalPaths, FontWeight,
    IntoElement,
};
use mk_icons::Icon;
use mk_ui::{Button, IconButton, Menu};

use super::tasks::{choice, neutral};
use crate::app::QuetzalApp;
use crate::canvas::store::{self, Row};
use crate::icons::{self, AppIcon};

mod flyout;
mod properties;
mod selection;
mod toolbar;

const ROW_H: f32 = 52.0;
const HEADER_H: f32 = 40.0;
const SIDE_W: f32 = 220.0;

impl QuetzalApp {
    pub(super) fn render_canvases(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.canvas.editing {
            return self.render_canvas_board(cx);
        }
        let visible = self.canvas.visible();
        let header = self.canvas_list_header(!visible.is_empty(), cx);
        let body = if visible.is_empty() {
            self.canvases_empty(cx)
        } else {
            uniform_list(
                "canvases",
                visible.len(),
                cx.processor(move |app, range: Range<usize>, _, cx| {
                    let rows = app.canvas.rows.clone();
                    let visible = app.canvas.visible();
                    range
                        .filter_map(|ix| {
                            let row = rows.get(*visible.get(ix)?)?;
                            Some(app.canvas_row(row, ix, cx))
                        })
                        .collect()
                }),
            )
            .track_scroll(self.canvas.scroll.clone())
            .flex_1()
            .min_h_0()
            .px(px(8.0))
            .pb(px(8.0))
            .into_any_element()
        };
        div()
            .id("canvas-list")
            .debug_selector(|| "canvas-list".into())
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .on_drop(cx.listener(|app, paths: &ExternalPaths, _, cx| {
                app.import_boards(paths.paths().to_vec(), cx);
            }))
            .child(header)
            .child(body)
            .into_any_element()
    }

    /// "Vinculado desde" and "Enlaza a" of the open board, when asked for.
    fn board_side(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.canvas.side_shown {
            return None;
        }
        let theme = self.theme;
        let c = theme.colors;
        let side = self.canvas.side.clone();
        let open = self
            .canvas
            .view
            .read(cx)
            .path()
            .map(std::path::Path::to_path_buf);
        let side = side.filter(|s| Some(&s.path) == open.as_ref());
        let mut panel = mk_ui::ScrollArea::new("board-side", &theme)
            .flex_none()
            .w(px(SIDE_W))
            .h_full()
            .flex()
            .flex_col()
            .gap(px(4.0))
            .p(px(10.0))
            .border_l_1()
            .border_color(c.surface_3);
        let Some(side) = side else {
            return Some(
                panel
                    .child(super::caption(&theme, "Buscando enlaces…"))
                    .into_any_element(),
            );
        };
        let lists = [
            (
                "VINCULADO DESDE",
                side.from,
                "board-from",
                "Nada enlaza aquí.",
            ),
            ("ENLAZA A", side.to, "board-to", "Sin vínculos."),
        ];
        for (title, rows, key, empty) in lists {
            panel = panel.child(
                div()
                    .flex_none()
                    .pt(px(4.0))
                    .child(super::caption(&theme, format!("{title} ({})", rows.len()))),
            );
            if rows.is_empty() {
                panel = panel.child(super::caption(&theme, empty).text_color(c.muted));
            }
            for (index, row) in rows.into_iter().enumerate() {
                let target = row.target.clone();
                panel = panel.child(
                    div()
                        .id((key, index))
                        .debug_selector(move || format!("{key}-{index}"))
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(8.0))
                        .bg(c.surface_2)
                        .child(icons::icon(row.icon, 12.0, c.muted))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .when(target.is_none(), |d| d.text_color(c.muted))
                                .child(row.label),
                        )
                        .when(target.is_none(), |d| {
                            d.child(super::caption(&theme, "No encontrado"))
                        })
                        .when_some(target, |d, target| {
                            d.cursor_pointer()
                                .hover(move |s| s.bg(c.surface_3))
                                .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                                    app.open_side(target.clone(), window, cx);
                                }))
                        }),
                );
            }
        }
        Some(panel.into_any_element())
    }

    fn canvas_list_header(&mut self, any: bool, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let weak = cx.weak_entity();
        let chosen = self.canvas.place.clone();
        let places = std::iter::once(None)
            .chain(
                self.canvas
                    .places
                    .iter()
                    .map(|(name, _)| Some(name.clone())),
            )
            .enumerate()
            .map(|(i, place)| {
                let label = place.clone().unwrap_or_else(|| "Todos los lugares".into());
                let checked = place == chosen;
                choice(
                    &weak,
                    format!("canvas-place-{i}"),
                    label,
                    checked,
                    move |app, _, cx| app.filter_canvases(place.clone(), cx),
                )
            })
            .collect();
        let place_text = chosen.unwrap_or_else(|| "Lugar".into());
        // Only the vault: nothing to choose.
        let places = (self.canvas.places.len() > 1)
            .then(|| self.task_menu("canvas-place", format!("{place_text}  ▾"), places, cx));
        div()
            .flex_none()
            .w_full()
            .px(px(16.0))
            .py(px(8.0))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.0))
            .child(
                div()
                    .flex_none()
                    .text_size(px(theme.typography.ui_size_xl))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Pizarras"),
            )
            .child(div().flex_1())
            .children(places)
            .child(self.import_menu(cx))
            // With an empty list the one action is in the middle.
            .when(any, |d| {
                d.child(
                    Button::primary("canvas-new", &theme, "Nueva pizarra").on_click(cx.listener(
                        |app, _: &ClickEvent, window, cx| app.ask_new_canvas(window, cx),
                    )),
                )
            })
            .into_any_element()
    }

    /// "Importar": files, or the folder of a Kayro export.
    fn import_menu(&self, cx: &mut Context<Self>) -> Menu {
        let theme = self.theme;
        let c = theme.colors;
        let weak = cx.weak_entity();
        let items = vec![
            choice(
                &weak,
                "import-files",
                "Archivos .excalidraw, PNG o SVG…",
                false,
                |app, _, cx| app.pick_import(false, cx),
            ),
            choice(
                &weak,
                "import-folder",
                "Carpeta de una exportación de Kayro…",
                false,
                |app, _, cx| app.pick_import(true, cx),
            ),
        ];
        let trigger = div()
            .id("canvas-import")
            .debug_selector(|| "canvas-import".into())
            .flex_none()
            .h(px(30.0))
            .px(px(12.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .rounded(px(15.0))
            .cursor_pointer()
            .bg(c.surface_3)
            .hover(move |s| s.bg(c.surface_4))
            .child(icons::icon(AppIcon::Import, 14.0, c.text))
            .child("Importar")
            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                app.toggle_task_menu("canvas-import", cx);
            }));
        self.menu_on("canvas-import", trigger, items, cx)
    }

    fn canvas_row(&self, row: &Row, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let c = theme.colors;
        let (open, rename, delete) = (row.path.clone(), row.path.clone(), row.path.clone());
        let quiet = neutral(theme);
        div()
            .id(("canvas", index))
            .w_full()
            .h(px(ROW_H))
            .py(px(2.0))
            .child(
                div()
                    .id(("canvas-row", index))
                    .debug_selector(move || format!("canvas-row-{index}"))
                    .size_full()
                    .px(px(12.0))
                    .flex()
                    .items_center()
                    .gap(px(10.0))
                    .rounded(px(10.0))
                    .cursor_pointer()
                    .hover(move |s| s.bg(c.surface_2))
                    .child(icons::icon(AppIcon::Canvas, 16.0, c.muted))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().truncate().child(row.name.clone()))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(theme.typography.ui_size_xs))
                                    .text_color(c.muted)
                                    .child(row.place.clone()),
                            ),
                    )
                    .child(
                        IconButton::new(format!("canvas-rename-{index}"), &quiet, Icon::Edit)
                            .size(28.0)
                            .icon_size(13.0)
                            .tooltip("Renombrar")
                            .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                app.ask_rename_canvas(rename.clone(), window, cx);
                            })),
                    )
                    .child(
                        IconButton::new(format!("canvas-delete-{index}"), &quiet, Icon::Trash)
                            .size(28.0)
                            .icon_size(13.0)
                            .tooltip("Mover a la papelera")
                            .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                app.ask_delete_canvas(delete.clone(), cx);
                            })),
                    )
                    .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                        app.open_canvas(open.clone(), window, cx);
                    })),
            )
            .into_any_element()
    }

    fn canvases_empty(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let c = theme.colors;
        let (title, hint) = if self.canvas.loaded {
            (
                "Aún no hay pizarras",
                "Diagramas y bocetos en archivos .excalidraw, dentro de tu bóveda.",
            )
        } else {
            ("Leyendo la bóveda…", "")
        };
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.0))
            .px(px(24.0))
            .text_color(c.muted)
            .child(icons::icon(AppIcon::Canvas, 40.0, c.muted))
            .child(title)
            .child(
                div()
                    .max_w(px(420.0))
                    .text_center()
                    .text_size(px(theme.typography.ui_size_sm))
                    .child(hint),
            )
            .when(self.canvas.loaded, |d| {
                d.child(
                    Button::primary("canvas-first", &theme, "Nueva pizarra").on_click(cx.listener(
                        |app, _: &ClickEvent, window, cx| app.ask_new_canvas(window, cx),
                    )),
                )
            })
            .into_any_element()
    }

    fn render_canvas_board(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let c = theme.colors;
        let quiet = neutral(theme);
        let view = self.canvas.view.read(cx);
        let path = view.path().map(std::path::Path::to_path_buf);
        let name = path.as_deref().map(store::name_of).unwrap_or_default();
        let conflict = view.in_conflict();
        let status = if view.error().is_some() {
            "Solo lectura"
        } else if view.is_loading() && view.editor().is_none() {
            ""
        } else if view.is_saving() {
            "Guardando…"
        } else if view.is_dirty() {
            "Sin guardar"
        } else {
            "Guardada"
        };
        let shown = self.canvas.side_shown;
        let tint = if shown { c.accent } else { c.muted };
        let links_button = div()
            .id("board-links")
            .debug_selector(|| "board-links".into())
            .flex_none()
            .size(px(28.0))
            .rounded(px(9.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .when(shown, |d| d.bg(c.surface_3))
            .hover(move |s| s.bg(c.surface_3))
            .tooltip(mk_ui::Tooltip::text(&theme, "Vínculos de la pizarra"))
            .child(icons::icon(AppIcon::Backlinks, 14.0, tint))
            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.toggle_board_links(cx)));
        let export_button = div()
            .id("board-export")
            .debug_selector(|| "board-export".into())
            .flex_none()
            .size(px(28.0))
            .rounded(px(9.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |s| s.bg(c.surface_3))
            .tooltip(mk_ui::Tooltip::text(&theme, "Exportar"))
            .child(icons::icon(AppIcon::ExportImage, 14.0, c.muted))
            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.ask_export(cx)));
        let actions = path.map(|path| {
            let rename = path.clone();
            div()
                .flex()
                .items_center()
                .gap(px(2.0))
                .child(links_button)
                .child(export_button)
                .child(
                    IconButton::new("board-rename", &quiet, Icon::Edit)
                        .size(28.0)
                        .icon_size(13.0)
                        .tooltip("Renombrar")
                        .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                            app.ask_rename_canvas(rename.clone(), window, cx);
                        })),
                )
                .child(
                    IconButton::new("board-delete", &quiet, Icon::Trash)
                        .size(28.0)
                        .icon_size(13.0)
                        .tooltip("Mover a la papelera")
                        .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                            app.ask_delete_canvas(path.clone(), cx);
                        })),
                )
        });
        let header = div()
            .flex_none()
            .h(px(HEADER_H))
            .px(px(12.0))
            .flex()
            .items_center()
            .gap(px(10.0))
            .child(
                Button::ghost("board-back", &quiet, "‹ Pizarras")
                    .size(mk_ui::ButtonSize::Sm)
                    .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                        app.show_canvas_list(window, cx);
                    })),
            )
            .child(div().flex_1().min_w_0().truncate().child(name))
            .child(super::caption(&theme, status).text_color(c.muted))
            .children(actions);
        let banner = conflict.then(|| {
            let mine = Button::ghost("board-mine", &theme, "Conservar la mía").on_click(
                cx.listener(|app, _: &ClickEvent, _, cx| {
                    app.canvas
                        .view
                        .update(cx, |view, cx| view.resolve_conflict(true, cx));
                }),
            );
            let disk = Button::secondary("board-disk", &theme, "Usar la del disco").on_click(
                cx.listener(|app, _: &ClickEvent, _, cx| {
                    app.canvas
                        .view
                        .update(cx, |view, cx| view.resolve_conflict(false, cx));
                }),
            );
            self.banner(
                "La pizarra cambió en disco mientras la editabas".into(),
                vec![mine.into_any_element(), disk.into_any_element()],
            )
        });
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .children(banner)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(self.canvas.view.clone()),
                    )
                    .children(self.board_side(cx)),
            )
            .into_any_element()
    }
}
