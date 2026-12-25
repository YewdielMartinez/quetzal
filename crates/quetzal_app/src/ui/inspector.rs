//! The right panel: note information, tags, backlinks and unlinked mentions.

use gpui::{div, prelude::*, px, AnyElement, ClickEvent, Context, IntoElement};
use mk_icons::{icon, Icon};
use mk_ui::ScrollArea;
use quetzal_vault::NoteKind;

use super::{caption, frame, INSPECTOR_W};
use crate::app::{BoardRef, NoteContext, QuetzalApp};
use crate::icons::{self, AppIcon};

fn kind_label(kind: NoteKind) -> &'static str {
    match kind {
        NoteKind::Note => "Nota",
        NoteKind::Memory => "Memoria",
        NoteKind::Table => "Tabla",
        NoteKind::Query => "Consulta",
        NoteKind::Chat => "Chat",
        NoteKind::Task => "Tarea",
        NoteKind::Board => "Tablero",
        NoteKind::Plan => "Plan",
        NoteKind::Document => "Documento",
    }
}

impl QuetzalApp {
    /// A board that points at what is on screen; a click opens it.
    pub(super) fn board_row(
        &self,
        id: (&'static str, usize),
        board: &BoardRef,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let c = self.theme.colors;
        let path = board.path.clone();
        div()
            .id(id)
            .debug_selector(move || format!("{}-{}", id.0, id.1))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.0))
            .px(px(8.0))
            .py(px(5.0))
            .rounded(px(8.0))
            .cursor_pointer()
            .bg(c.surface_2)
            .hover(move |s| s.bg(c.surface_3))
            .child(icons::icon(AppIcon::Canvas, 12.0, c.muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(board.title.clone()),
            )
            .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                app.open_canvas(path.clone(), window, cx);
            }))
            .into_any_element()
    }

    pub(super) fn render_inspector(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let mut panel = ScrollArea::new("inspector", &theme)
            .w_full()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(12.0));
        // A diary note puts its day first; a day without a note has nothing else.
        let day = self.day_sections(cx);
        if !day.is_empty() {
            // Air between the day and what follows about the note.
            panel = panel.children(day).child(div().flex_none().h(px(6.0)));
        }
        match self.context.clone() {
            Some(context) => {
                if context.review.is_some() {
                    for child in self.review_sections(cx) {
                        panel = panel.child(child);
                    }
                }
                for child in self.inspector_sections(&context, cx) {
                    panel = panel.child(child);
                }
            }
            None if self.journal.blank.is_some() => {}
            None => {
                panel = panel.child(caption(
                    &theme,
                    if self.tabs.active().is_some() {
                        "Buscando enlaces…"
                    } else {
                        "Sin nota abierta"
                    },
                ));
            }
        }
        let chrome = frame::chrome(&theme, self.settings.frame);
        chrome
            .panel_box()
            .w(px(INSPECTOR_W))
            .flex_none()
            .when(chrome.floating(), |d| d.ml(px(frame::GUTTER)))
            .when_some(chrome.line, |d, color| d.border_l_1().border_color(color))
            .child(panel)
            .into_any_element()
    }

    fn inspector_sections(
        &mut self,
        context: &NoteContext,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = self.theme;
        let c = theme.colors;
        let field = |name: &'static str, value: String| {
            div()
                .flex_none()
                .flex()
                .gap(px(8.0))
                .child(
                    div()
                        .w(px(64.0))
                        .flex_none()
                        .text_color(c.muted)
                        .child(name),
                )
                .child(div().flex_1().min_w_0().child(value))
                .into_any_element()
        };
        let section = |glyph: AnyElement, text: String| {
            div()
                .flex_none()
                .pt(px(12.0))
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(glyph)
                .child(caption(&theme, text))
                .into_any_element()
        };

        let mut out = vec![
            caption(&theme, "INFORMACIÓN").into_any_element(),
            field("Tipo", kind_label(context.kind).into()),
        ];
        if let Some(project) = &context.project {
            out.push(field("Proyecto", project.clone()));
        }
        if let Some(source) = &context.source {
            out.push(field("Origen", source.clone()));
        }

        if !context.tags.is_empty() {
            out.push(section(
                icon(Icon::Tag, 12.0, c.muted).into_any_element(),
                "ETIQUETAS".into(),
            ));
            out.push(
                div()
                    .flex_none()
                    .flex()
                    .flex_wrap()
                    .gap(px(4.0))
                    .children(context.tags.iter().map(|tag| {
                        div()
                            .px(px(8.0))
                            .py(px(2.0))
                            .rounded(px(10.0))
                            .bg(c.surface_3)
                            .text_size(px(theme.typography.ui_size_sm))
                            .child(format!("#{tag}"))
                    }))
                    .into_any_element(),
            );
        }

        let lists = [
            (
                AppIcon::Backlinks,
                "ENLAZAN AQUÍ",
                &context.backlinks,
                "Ninguna nota enlaza esta.",
                "back",
            ),
            (
                AppIcon::UnlinkedMention,
                "MENCIONES SIN ENLACE",
                &context.mentions,
                "Sin menciones.",
                "mention",
            ),
        ];
        // A plan or document lists what links to it among its review sections.
        let reviewed = usize::from(context.review.is_some());
        for (glyph, name, references, empty, key) in lists.into_iter().skip(reviewed) {
            // The boards that point here count with the notes that do.
            let boards = if key == "back" {
                context.boards.as_slice()
            } else {
                &[]
            };
            out.push(section(
                icons::icon(glyph, 12.0, c.muted).into_any_element(),
                format!("{name} ({})", references.len() + boards.len()),
            ));
            if references.is_empty() && boards.is_empty() {
                out.push(caption(&theme, empty).into_any_element());
            }
            for (index, reference) in references.iter().enumerate() {
                let id = reference.id.clone();
                out.push(
                    div()
                        .id((key, index))
                        .flex_none()
                        .flex()
                        .flex_col()
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(8.0))
                        .cursor_pointer()
                        .bg(c.surface_2)
                        .hover(move |s| s.bg(c.surface_3))
                        .child(reference.title.clone())
                        .children(reference.text.clone().map(|text| {
                            div()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(theme.typography.ui_size_sm))
                                .text_color(c.muted)
                                .child(text)
                        }))
                        .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                            app.open_note(&id, window, cx);
                        }))
                        .into_any_element(),
                );
            }
            for (index, board) in boards.iter().enumerate() {
                out.push(self.board_row(("back-board", index), board, cx));
            }
        }
        out.push(
            div()
                .id("send-selachi")
                .flex_none()
                .mt(px(12.0))
                .px(px(8.0))
                .py(px(6.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .rounded(px(8.0))
                .cursor_pointer()
                .text_color(c.muted)
                .hover(move |s| s.bg(c.surface_3).text_color(c.text))
                .child(icons::icon(AppIcon::SendTo, 14.0, c.muted))
                .child("Enviar a Selachi")
                .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.send_to_selachi(cx)))
                .into_any_element(),
        );
        out
    }
}
