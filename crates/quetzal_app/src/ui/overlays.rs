//! The palette and the dialogs, above everything else.

use gpui::{
    div, prelude::*, px, AnyElement, ClickEvent, Context, Focusable as _, IntoElement, Window,
};
use mk_icons::Icon;
use mk_ui::command_palette::{CommandItem, CommandPalette};
use mk_ui::dialog::Dialog as Modal;
use mk_ui::Button;

use crate::app::{Choice, Dialog, PaletteKind, QuetzalApp};
use crate::icons::{self, AppIcon};
use quetzal_vault::NoteKind;

impl QuetzalApp {
    pub(super) fn render_palette(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let palette = self.palette.as_ref()?;
        let theme = self.theme;
        let app = cx.weak_entity();
        let items: Vec<CommandItem> = palette
            .hits
            .iter()
            .enumerate()
            .map(|(index, hit)| {
                let (group, glyph) = match &hit.choice {
                    Choice::Note(_) => ("Notas", Icon::Note),
                    Choice::Board { .. } | Choice::CardBoard(_) => {
                        ("Pizarras", icons::lent(AppIcon::Canvas))
                    }
                    Choice::Command(_) => ("Comandos", Icon::Bolt),
                    Choice::CardNote(id) => match self.index_kind(id) {
                        NoteKind::Task => ("Tareas", icons::lent(AppIcon::Task)),
                        NoteKind::Plan => ("Planes", icons::lent(AppIcon::Plan)),
                        NoteKind::Document => ("Documentos", icons::lent(AppIcon::Document)),
                        _ => ("Notas", Icon::Note),
                    },
                };
                let mut item = CommandItem::new(format!("hit-{index}"), hit.label.clone())
                    .group(group)
                    .icon(glyph)
                    .match_positions(hit.positions.clone());
                if !hit.detail.is_empty() {
                    item = match hit.choice {
                        Choice::Command(_) => item.shortcut(hit.detail.clone()),
                        _ => item.description(hit.detail.clone()),
                    };
                }
                let (app, choice) = (app.clone(), hit.choice.clone());
                item.on_select(move |window, cx| {
                    let (app, choice) = (app.clone(), choice.clone());
                    // After the palette has dismissed itself and restored the focus.
                    window.defer(cx, move |window, cx| {
                        let _ = app.update(cx, |app, cx| app.choose(choice, window, cx));
                    });
                })
            })
            .collect();
        let searching = palette.kind == PaletteKind::Search;
        let empty = if searching && palette.input.read(cx).is_blank() {
            "Escribe para buscar"
        } else {
            "Sin coincidencias"
        };
        Some(
            CommandPalette::new("palette", &theme)
                .open(true)
                .input(palette.input.clone())
                .filtered_externally(true)
                .items(items)
                .width(px(620.0))
                .empty_label(empty)
                .on_dismiss(move |_, cx| {
                    let _ = app.update(cx, |app, cx| app.close_palette(cx));
                })
                .into_any_element(),
        )
    }

    pub(super) fn render_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if std::mem::take(&mut self.typing.focus_dialog) {
            if let Some(Dialog::Release(state)) = &self.dialog {
                let handle = state.version.focus_handle(cx);
                window.defer(cx, move |window, _| window.focus(&handle));
            }
            if let Some(
                Dialog::NewNote { field, .. }
                | Dialog::Rename { field, .. }
                | Dialog::NewCanvas { field, .. }
                | Dialog::RenameCanvas { field, .. }
                | Dialog::CanvasLink { field, .. },
            ) = &self.dialog
            {
                let handle = field.focus_handle(cx);
                // After this frame, when the dialog has taken the focus for itself.
                window.defer(cx, move |window, _| window.focus(&handle));
            }
        }
        let theme = self.theme;
        let c = theme.colors;
        let (title, body, confirm) = match self.dialog.as_ref()? {
            Dialog::NewNote {
                field,
                folder,
                templates,
                template,
                ..
            } => {
                let place = if folder.is_empty() {
                    String::new()
                } else {
                    format!("En {folder}")
                };
                let body = div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(field.clone())
                    .child(div().text_color(c.muted).child("Empezar con"))
                    .child(
                        div().flex().flex_wrap().gap(px(6.0)).children(
                            std::iter::once("En blanco")
                                .chain(templates.iter().map(|t| t.name.as_str()))
                                .enumerate()
                                .map(|(index, name)| {
                                    let choice = index.checked_sub(1);
                                    let chosen = choice == *template;
                                    div()
                                        .id(("new-note-template", index))
                                        .px(px(10.0))
                                        .py(px(3.0))
                                        .rounded(px(7.0))
                                        .border_1()
                                        .border_color(c.surface_4)
                                        .cursor_pointer()
                                        .when(chosen, |d| {
                                            d.bg(c.accent)
                                                .border_color(c.accent)
                                                .text_color(c.on_accent)
                                        })
                                        .when(!chosen, |d| d.hover(move |s| s.bg(c.surface_3)))
                                        .child(name.to_string())
                                        .on_click(cx.listener(move |app, _, _, cx| {
                                            app.choose_template(choice, cx);
                                        }))
                                }),
                        ),
                    )
                    .child(div().text_color(c.muted).child(place));
                ("Nueva nota", body, "Crear")
            }
            Dialog::Rename { field, .. } => {
                ("Renombrar nota", div().child(field.clone()), "Renombrar")
            }
            Dialog::Delete { title, .. } => {
                let body = div().child(format!(
                    "«{title}» se borrará del disco. No se puede deshacer."
                ));
                ("Eliminar nota", body, "Eliminar")
            }
            Dialog::NewCanvas { place, field, .. } => {
                let body = div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(field.clone())
                    .child(div().text_color(c.muted).child(format!("En {place}")));
                ("Nueva pizarra", body, "Crear")
            }
            Dialog::RenameCanvas { field, .. } => {
                ("Renombrar pizarra", div().child(field.clone()), "Renombrar")
            }
            Dialog::CanvasLink { field, .. } => {
                ("Agregar enlace", div().child(field.clone()), "Agregar")
            }
            Dialog::DeleteCanvas { path } => {
                let body = div().child(format!(
                    "«{}» se moverá a la papelera de reciclaje.",
                    crate::canvas::store::name_of(path)
                ));
                ("Eliminar pizarra", body, "Mover a la papelera")
            }
            Dialog::ImportReport(lines) => {
                let body =
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .children(lines.iter().enumerate().map(|(i, line)| {
                            div()
                                .when(i > 0, |d| d.text_color(c.muted))
                                .child(line.clone())
                        }));
                ("Importación", body, "Entendido")
            }
            Dialog::Export(state) => ("Exportar pizarra", self.export_body(state, cx), "Exportar"),
            Dialog::Carry(state) => (
                "Pasar lo pendiente a hoy",
                self.carry_body(state, cx),
                "Pasar a hoy",
            ),
            Dialog::Release(state) => (
                "Resumen de versión",
                self.release_body(state, cx),
                if state.busy { "Creando…" } else { "Crear" },
            ),
            Dialog::Documents { names, .. } => {
                let more = names.len().saturating_sub(6);
                let body = div()
                    .flex()
                    .flex_col()
                    .gap(px(8.0))
                    .child(
                        "Estos archivos de tus proyectos enlazan la nota con su nombre \
                         anterior. Si no los cambias, quedan como están.",
                    )
                    .children(
                        names
                            .iter()
                            .take(6)
                            .map(|n| div().text_color(c.muted).truncate().child(n.clone())),
                    )
                    .when(more > 0, |d| {
                        d.child(div().text_color(c.muted).child(format!("y {more} más")))
                    });
                ("¿Actualizar los documentos?", body, "No cambiarlos")
            }
        };
        let rewrites = matches!(self.dialog, Some(Dialog::Documents { .. }));
        let report = matches!(self.dialog, Some(Dialog::ImportReport(_)));
        let footer = div()
            .flex()
            .justify_end()
            .gap(px(8.0))
            .children((!report).then(|| {
                if rewrites {
                    Button::ghost("dialog-rewrite", &theme, "Actualizar documentos").on_click(
                        cx.listener(|app, _: &ClickEvent, window, cx| {
                            app.rewrite_documents(window, cx);
                        }),
                    )
                } else {
                    Button::ghost("dialog-cancel", &theme, "Cancelar").on_click(
                        cx.listener(|app, _: &ClickEvent, window, cx| app.close_dialog(window, cx)),
                    )
                }
            }))
            .child(Button::primary("dialog-ok", &theme, confirm).on_click(
                cx.listener(|app, _: &ClickEvent, window, cx| app.confirm_dialog(window, cx)),
            ));
        let app = cx.weak_entity();
        Some(
            Modal::new("dialog", &theme)
                .open(true)
                .title(title)
                .width(420.0)
                .footer(footer)
                .on_close(move |window, cx| {
                    let _ = app.update(cx, |app, cx| app.close_dialog(window, cx));
                })
                .child(body)
                .into_any_element(),
        )
    }
}
