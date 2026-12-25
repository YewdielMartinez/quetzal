//! The review of the open plan or document: a bar under the note's header, and its sections in
//! the side panel (or in place of the note when there is no room for one).

use gpui::{div, prelude::*, px, AnyElement, ClickEvent, Context, IntoElement, SharedString};
use mk_icons::{icon, Icon};
use mk_ui::{Button, ButtonSize, IconButton, ScrollArea};
use quetzal_vault::{Comment, PlanStatus};

use super::plans::{state_color, tag, CHANGED};
use super::tasks::{choice, neutral};
use super::{caption, frame};
use crate::app::QuetzalApp;
use crate::icons::{self, AppIcon};
use crate::plans::model::{progress_label, state_label, STATES};
use crate::plans::review::Review;

impl QuetzalApp {
    /// The review of the note on screen, once read.
    pub(super) fn open_review(&self) -> Option<&Review> {
        let tab = self.tabs.active()?;
        let context = self.context.as_ref().filter(|c| c.id == tab.id)?;
        context.review.as_ref()
    }

    fn state_control(&mut self, review: &Review, cx: &mut Context<Self>) -> AnyElement {
        let theme = self.theme;
        let color = review
            .status
            .map_or(theme.colors.muted, |s| state_color(&theme, s));
        let label = review.status.map_or("Sin revisar", state_label);
        if !review.plan || review.read_only {
            return tag(&theme, label, color).into_any_element();
        }
        let app = cx.weak_entity();
        let items = STATES
            .map(|state| {
                let label = state_label(state);
                choice(
                    &app,
                    label,
                    label,
                    review.status == Some(state),
                    move |app, _, cx| app.set_review_state(state, cx),
                )
            })
            .into();
        let trigger = tag(&theme, format!("{label}  ▾"), color)
            .h(px(26.0))
            .id("plan-status")
            .cursor_pointer()
            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                app.toggle_task_menu("plan-status-menu", cx);
            }));
        self.menu_on("plan-status-menu", trigger, items, cx)
            .into_any_element()
    }

    /// The bar under the header of a plan or document. `panel` says whether the side panel is
    /// on screen.
    pub(super) fn review_bar(&mut self, panel: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let review = self.open_review()?.clone();
        let theme = self.theme;
        let quiet = neutral(theme);
        let c = theme.colors;
        let state = self.state_control(&review, cx);
        let count = review.comments.len();
        let details = (!panel).then(|| {
            let label = match count {
                _ if self.planning.sheet => "Volver al texto".to_string(),
                0 => "Revisión".to_string(),
                n => format!("Revisión · {n}"),
            };
            Button::ghost("review-details", &quiet, label)
                .size(ButtonSize::Sm)
                .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                    app.planning.sheet = !app.planning.sheet;
                    cx.notify();
                }))
        });
        let tasks = review
            .plan
            .then(|| caption(&theme, progress_label(review.done(), review.tasks.len())));
        let split = review.plan.then(|| {
            Button::secondary("review-split", &quiet, "Dividir en tareas")
                .size(ButtonSize::Sm)
                .on_click(cx.listener(|app, _: &ClickEvent, _, cx| app.open_split(cx)))
        });
        let decide = (!review.read_only).then(|| {
            let changes = Button::secondary("review-changes", &quiet, "Pedir cambios")
                .size(ButtonSize::Sm)
                .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                    app.open_comment(true, window, cx);
                }));
            let approved = review.status == Some(PlanStatus::Approved) && !review.changed;
            let approve = Button::primary(
                "review-approve",
                &theme,
                if approved { "Aprobado" } else { "Aprobar" },
            )
            .size(ButtonSize::Sm)
            .disabled(approved)
            .on_click(cx.listener(|app, _: &ClickEvent, _, cx| {
                app.set_review_state(PlanStatus::Approved, cx);
            }));
            div()
                .flex_none()
                .flex()
                .gap(px(8.0))
                .child(changes)
                .child(approve)
        });
        let form = self.comment_form(true, cx);
        Some(
            div()
                .debug_selector(|| "review-bar".into())
                .flex_none()
                .mx(px(12.0))
                .mb(px(4.0))
                .p(px(8.0))
                .flex()
                .flex_col()
                .gap(px(8.0))
                .rounded(px(10.0))
                .bg(c.surface_2)
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(state)
                        .children(review.changed.then(|| tag(&theme, CHANGED, c.warning)))
                        .children(tasks)
                        .child(div().flex_1())
                        .children(details)
                        .children(split)
                        .children(decide),
                )
                .children(form)
                .into_any_element(),
        )
    }

    /// The comment box, where it was opened from: the bar asks for changes, the panel comments.
    fn comment_form(&mut self, in_bar: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = neutral(self.theme);
        let id = &self.tabs.active()?.id;
        let form = self
            .planning
            .form
            .as_ref()
            .filter(|f| &f.id == id && f.changes == in_bar)?;
        let (field, chosen, changes) = (form.field.clone(), form.heading.clone(), form.changes);
        let app = cx.weak_entity();
        let headings = self.open_review().map(|r| r.headings.clone());
        let mut items = vec![choice(
            &app,
            "about-all",
            "Todo el documento",
            chosen.is_none(),
            |app, _, cx| app.comment_on(None, cx),
        )];
        items.extend(headings.into_iter().flatten().map(|h| {
            let value = (h.key.clone(), h.text.clone());
            let checked = chosen.as_ref().is_some_and(|c| c.0 == h.key);
            choice(&app, h.key, h.text, checked, move |app, _, cx| {
                app.comment_on(Some(value.clone()), cx);
            })
        }));
        let about = chosen.map_or_else(|| "Todo el documento".to_string(), |c| c.1);
        let about = self.task_menu("comment-about", format!("Sobre: {about}  ▾"), items, cx);
        let send = if changes { "Enviar" } else { "Comentar" };
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(field)
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .child(about)
                        .child(div().flex_1())
                        .child(
                            Button::ghost("comment-cancel", &theme, "Cancelar")
                                .size(ButtonSize::Sm)
                                .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                                    app.close_comment(window, cx);
                                })),
                        )
                        .child(
                            Button::secondary("comment-send", &theme, send)
                                .size(ButtonSize::Sm)
                                .on_click(
                                    cx.listener(|app, _: &ClickEvent, _, cx| app.send_comment(cx)),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }

    fn comment_card(&self, comment: &Comment, cx: &mut Context<Self>) -> AnyElement {
        let theme = neutral(self.theme);
        let c = theme.colors;
        let id = comment.id;
        div()
            .flex_none()
            .flex()
            .items_start()
            .gap(px(6.0))
            .px(px(8.0))
            .py(px(5.0))
            .rounded(px(8.0))
            .bg(c.surface_2)
            .child(div().flex_1().min_w_0().child(comment.text.clone()))
            .child(
                IconButton::new(
                    SharedString::from(format!("comment-remove-{id}")),
                    &theme,
                    Icon::Close,
                )
                .size(20.0)
                .icon_size(9.0)
                .tooltip("Quitar comentario")
                .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                    app.remove_comment(id, cx);
                })),
            )
            .into_any_element()
    }

    fn comment_sections(&mut self, review: &Review, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = neutral(self.theme);
        let c = theme.colors;
        let add = IconButton::new("comment-add", &theme, Icon::Plus)
            .size(22.0)
            .icon_size(11.0)
            .tooltip("Comentar")
            .on_click(cx.listener(|app, _: &ClickEvent, window, cx| {
                app.open_comment(false, window, cx);
            }));
        let mut out = vec![self.panel_title(
            icon(Icon::Chat, 12.0, c.muted).into_any_element(),
            format!("COMENTARIOS ({})", review.comments.len()),
            (!review.read_only).then(|| add.into_any_element()),
        )];
        out.extend(self.comment_form(false, cx));
        if review.comments.is_empty() {
            out.push(caption(&theme, "Sin comentarios.").into_any_element());
        }
        let whole: Vec<&Comment> = review.about(None).collect();
        if !whole.is_empty() {
            out.push(caption(&theme, "Todo el documento").into_any_element());
            out.extend(whole.into_iter().map(|m| self.comment_card(m, cx)));
        }
        for (index, heading) in review.headings.iter().enumerate() {
            let found: Vec<&Comment> = review.about(Some(&heading.key)).collect();
            if found.is_empty() {
                continue;
            }
            let key = heading.key.clone();
            out.push(
                caption(&theme, heading.text.clone())
                    .id(("comment-heading", index))
                    .cursor_pointer()
                    .hover(move |s| s.text_color(c.text))
                    .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                        app.go_to_heading(&key, window, cx);
                    }))
                    .into_any_element(),
            );
            out.extend(found.into_iter().map(|m| self.comment_card(m, cx)));
        }
        let lost: Vec<&Comment> = review.unplaced().collect();
        if !lost.is_empty() {
            out.push(
                caption(&theme, "Sin ubicar")
                    .text_color(c.warning)
                    .into_any_element(),
            );
            for comment in lost {
                if !comment.title.is_empty() {
                    let was = format!("Estaba en «{}»", comment.title);
                    out.push(
                        caption(&theme, was)
                            .font_weight(gpui::FontWeight::NORMAL)
                            .into_any_element(),
                    );
                }
                out.push(self.comment_card(comment, cx));
            }
        }
        out
    }

    pub(super) fn panel_title(
        &self,
        glyph: AnyElement,
        text: String,
        action: Option<AnyElement>,
    ) -> AnyElement {
        div()
            .flex_none()
            .pt(px(12.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(glyph)
            .child(caption(&self.theme, text).flex_1())
            .children(action)
            .into_any_element()
    }

    /// Tasks, comments, links and what links here.
    pub(super) fn review_sections(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(review) = self.open_review().cloned() else {
            return Vec::new();
        };
        let theme = self.theme;
        let c = theme.colors;
        let mut out = Vec::new();
        if review.plan {
            out.push(self.panel_title(
                icons::icon(AppIcon::Task, 12.0, c.muted).into_any_element(),
                format!("TAREAS ({} de {})", review.done(), review.tasks.len()),
                None,
            ));
            if review.tasks.is_empty() {
                out.push(
                    caption(&theme, "Usa «Dividir en tareas» para crearlas.").into_any_element(),
                );
            }
            for (index, task) in review.tasks.iter().enumerate() {
                let id = task.id.clone();
                let (which, color) = if task.done {
                    (AppIcon::TaskDone, c.success)
                } else {
                    (AppIcon::Task, c.muted)
                };
                out.push(
                    div()
                        .id(("plan-task", index))
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(6.0))
                        .px(px(8.0))
                        .py(px(5.0))
                        .rounded(px(8.0))
                        .bg(c.surface_2)
                        .cursor_pointer()
                        .hover(move |s| s.bg(c.surface_3))
                        .child(icons::icon(which, 12.0, color))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(task.title.clone()),
                        )
                        .child(caption(&theme, task.status.clone()))
                        .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                            app.open_note(&id, window, cx);
                        }))
                        .into_any_element(),
                );
            }
        }
        out.extend(self.comment_sections(&review, cx));
        out.extend(self.link_sections(&review, cx));
        out
    }

    /// The panel's sections in place of the note, where there is no room beside it.
    pub(super) fn review_sheet(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let sections = self.review_sections(cx);
        ScrollArea::new("review-sheet", &self.theme)
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .px(px(16.0))
            .pb(px(frame::GUTTER))
            .children(sections)
            .into_any_element()
    }
}
