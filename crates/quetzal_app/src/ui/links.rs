//! "Vínculos" and "Vinculado desde" of a plan or document.

use gpui::{div, prelude::*, px, AnyElement, ClickEvent, Context, IntoElement, SharedString};
use mk_icons::Icon;
use mk_ui::{Button, ButtonSize, IconButton};
use quetzal_vault::{Link, LinkKind, LinkTarget};

use super::caption;
use super::tasks::neutral;
use crate::app::QuetzalApp;
use crate::icons::{self, AppIcon};
use crate::plans::review::{LinkRow, Review};

impl QuetzalApp {
    fn review_link_row(&self, index: usize, row: &LinkRow, cx: &mut Context<Self>) -> AnyElement {
        let theme = neutral(self.theme);
        let c = theme.colors;
        let missing = row.target == LinkTarget::Missing;
        let which = if row.text.contains("dronte://") {
            AppIcon::LinkDronte
        } else if row.text.contains("selachi://") {
            AppIcon::LinkSelachi
        } else if row.text.contains("quetzal://task/") {
            AppIcon::Task
        } else {
            AppIcon::Note
        };
        let link = Link {
            kind: LinkKind::Referencia,
            text: row.text.clone(),
            target: row.target.clone(),
        };
        let text = row.text.clone();
        div()
            .id(("review-link", index))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.0))
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(8.0))
            .bg(c.surface_2)
            .cursor_pointer()
            .hover(move |s| s.bg(c.surface_3))
            .child(icons::icon(which, 12.0, c.muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(missing, |d| d.text_color(c.muted))
                    .child(row.label.clone()),
            )
            .when(missing, |d| d.child(caption(&theme, "No encontrado")))
            .when(row.removable, |d| {
                d.child(
                    IconButton::new(
                        SharedString::from(format!("review-link-remove-{index}")),
                        &theme,
                        Icon::Close,
                    )
                    .size(20.0)
                    .icon_size(9.0)
                    .tooltip("Quitar vínculo")
                    .on_click(cx.listener(
                        move |app, _: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            app.remove_review_link(text.clone(), cx);
                        },
                    )),
                )
            })
            .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                app.open_link(&link, window, cx);
            }))
            .into_any_element()
    }

    fn link_picker(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = neutral(self.theme);
        let c = theme.colors;
        let id = &self.tabs.active()?.id;
        let picker = self.planning.picker.as_ref().filter(|p| &p.id == id)?;
        let field = picker.field.clone();
        let choices = self.link_choices(cx);
        let empty = choices.is_empty();
        Some(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .p(px(6.0))
                .rounded(px(8.0))
                .bg(c.surface_2)
                .child(field)
                .children(choices.into_iter().enumerate().map(|(i, choice)| {
                    let target = choice.id;
                    div()
                        .id(("link-choice", i))
                        .flex()
                        .gap(px(6.0))
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(c.surface_3))
                        .child(div().flex_1().min_w_0().truncate().child(choice.title))
                        .child(caption(&theme, choice.kind))
                        .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                            app.add_review_link(&target, cx);
                        }))
                }))
                .when(empty, |d| {
                    d.child(
                        div()
                            .px(px(8.0))
                            .text_color(c.muted)
                            .child("Sin coincidencias"),
                    )
                })
                .into_any_element(),
        )
    }

    pub(super) fn link_sections(
        &mut self,
        review: &Review,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = neutral(self.theme);
        let c = theme.colors;
        let add = Button::ghost("review-link-add", &theme, "+ Vínculo")
            .size(ButtonSize::Sm)
            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                app.open_link_picker(window, cx);
            }));
        let mut out = vec![self.panel_title(
            icons::icon(AppIcon::Attachment, 12.0, c.muted).into_any_element(),
            format!("VÍNCULOS ({})", review.links.len()),
            (!review.read_only).then(|| add.into_any_element()),
        )];
        out.extend(self.link_picker(cx));
        out.extend(
            review
                .links
                .iter()
                .enumerate()
                .map(|(i, row)| self.review_link_row(i, row, cx)),
        );
        let boards = self
            .context
            .as_ref()
            .map_or_else(Vec::new, |c| c.boards.clone());
        out.push(self.panel_title(
            icons::icon(AppIcon::Backlinks, 12.0, c.muted).into_any_element(),
            format!("VINCULADO DESDE ({})", review.incoming.len() + boards.len()),
            None,
        ));
        if review.incoming.is_empty() && boards.is_empty() {
            out.push(caption(&theme, "Nada enlaza aquí todavía.").into_any_element());
        }
        for (index, from) in review.incoming.iter().enumerate() {
            let id = from.id.clone();
            out.push(
                div()
                    .id(("review-from", index))
                    .flex_none()
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(8.0))
                    .bg(c.surface_2)
                    .cursor_pointer()
                    .hover(move |s| s.bg(c.surface_3))
                    .child(div().truncate().child(from.title.clone()))
                    .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                        app.open_note(&id, window, cx);
                    }))
                    .into_any_element(),
            );
        }
        for (index, board) in boards.iter().enumerate() {
            out.push(self.board_row(("review-board", index), board, cx));
        }
        out
    }
}
