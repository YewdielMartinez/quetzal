//! The lower sections of the open task: what blocks it, its links, files and log.

use gpui::{
    div, prelude::*, px, AnyElement, ClickEvent, Context, IntoElement, SharedString, Window,
};
use mk_icons::Icon;
use mk_ui::{Button, ButtonSize, IconButton, Tooltip};
use quetzal_vault::{Link, LinkKind, LinkTarget};

use super::chips::neutral;
use super::detail::link_name;
use crate::app::QuetzalApp;
use crate::icons::{self, AppIcon};
use crate::tasks::Pick;
use crate::tasks::{friendly, model};

fn attachment(text: &str) -> bool {
    text.to_lowercase().starts_with("[[tareas/adjuntos/")
}

fn open_label(target: &LinkTarget) -> &'static str {
    match target {
        LinkTarget::Uri(u) if u.starts_with("dronte://") => "Abrir en Dronte",
        LinkTarget::Uri(u) if u.starts_with("selachi://") => "Abrir en Selachi",
        LinkTarget::Missing => "No encontrado",
        _ => "Abrir",
    }
}

impl QuetzalApp {
    /// A row of a link: its name, where it leads and a way to take it off.
    fn link_row(
        &self,
        id: SharedString,
        which: AppIcon,
        text: &str,
        link: Option<Link>,
        blocker: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = neutral(self.theme);
        let c = theme.colors;
        let missing = link
            .as_ref()
            .is_some_and(|l| l.target == LinkTarget::Missing);
        let open = link.map(|link| {
            let label = open_label(&link.target);
            Button::ghost(SharedString::from(format!("{id}-open")), &theme, label)
                .size(ButtonSize::Sm)
                .disabled(missing)
                .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                    app.open_link(&link, window, cx);
                }))
        });
        let value = text.to_string();
        let uri = text.trim().trim_start_matches("[[").trim_end_matches("]]");
        let (name, place, full) = match friendly::dronte_name(uri) {
            Some((name, place)) => (name, place, Some(uri.to_string())),
            None => (link_name(text), String::new(), None),
        };
        div()
            .flex_none()
            .w_full()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(icons::icon(which, 13.0, c.muted))
            .child(
                div()
                    .id(SharedString::from(format!("{id}-name")))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .gap(px(8.0))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .when_some(full, |d, full| d.tooltip(Tooltip::text(&theme, full)))
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .when(missing, |d| d.text_color(c.muted))
                            .child(name),
                    )
                    .child(div().flex_none().text_color(c.muted).child(place)),
            )
            .children(open)
            .child(
                IconButton::new(
                    SharedString::from(format!("{id}-remove")),
                    &theme,
                    Icon::Close,
                )
                .size(24.0)
                .icon_size(10.0)
                .tooltip("Quitar")
                .on_click(cx.listener(move |app, _: &ClickEvent, _, cx| {
                    if blocker {
                        app.remove_blocker(&value, cx);
                    } else {
                        app.remove_link(&value, cx);
                    }
                })),
            )
            .into_any_element()
    }

    pub(super) fn picker_box(&mut self, kind: Pick, cx: &mut Context<Self>) -> Option<AnyElement> {
        let theme = neutral(self.theme);
        let c = theme.colors;
        let field = self
            .tasks
            .detail
            .as_ref()?
            .picker
            .as_ref()
            .filter(|p| p.kind == kind)?
            .field
            .clone();
        let choices = self.pick_choices(cx);
        let empty = choices.is_empty();
        Some(
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .p(px(6.0))
                .rounded(px(8.0))
                .bg(c.surface_2)
                .child(field)
                .children(choices.into_iter().enumerate().map(|(i, (value, label))| {
                    div()
                        .id(("pick", i))
                        .px(px(8.0))
                        .py(px(3.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(c.surface_3))
                        .child(label)
                        .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                            app.pick(value.clone(), window, cx);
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

    fn pick_click(
        kind: Pick,
        cx: &mut Context<Self>,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static + use<> {
        let app = cx.weak_entity();
        move |_, window, cx| {
            // A failed update means the window is gone.
            let _ = app.update(cx, |app, cx| app.open_picker(kind, window, cx));
        }
    }

    pub(super) fn detail_links(&mut self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let theme = neutral(self.theme);
        let c = theme.colors;
        let Some(detail) = &self.tasks.detail else {
            return Vec::new();
        };
        let (blockers, links) = (detail.task.blocked_by.clone(), detail.task.links.clone());
        let (resolved, incoming) = (detail.links.clone(), detail.incoming.clone());
        let found = |text: &str, kind: LinkKind| {
            resolved
                .iter()
                .find(|l| l.kind == kind && l.text == text)
                .cloned()
        };
        let plus = |id: &'static str, tooltip: &'static str| {
            IconButton::new(id, &theme, Icon::Plus)
                .size(24.0)
                .icon_size(12.0)
                .tooltip(tooltip)
        };
        // An empty section is only a "+" button.
        let mut empty: Vec<AnyElement> = Vec::new();
        let mut out: Vec<AnyElement> = Vec::new();
        if blockers.is_empty() {
            let add = Button::outlined("add-blocker", &theme, "+ Bloqueo")
                .size(ButtonSize::Sm)
                .on_click(Self::pick_click(Pick::Blocker, cx));
            empty.push(add.into_any_element());
        } else {
            let action =
                plus("add-blocker", "Añadir bloqueo").on_click(Self::pick_click(Pick::Blocker, cx));
            let mut section = self.section("Bloqueada por", Some(action.into_any_element()));
            for (i, text) in blockers.iter().enumerate() {
                let link = found(text, LinkKind::Bloquea);
                let id = format!("blocker-{i}").into();
                section =
                    section.child(self.link_row(id, AppIcon::TaskBlocked, text, link, true, cx));
            }
            out.push(section.into_any_element());
        }

        let (attached, plain): (Vec<&String>, Vec<&String>) =
            links.iter().partition(|l| attachment(l));
        if plain.is_empty() {
            let add = Button::outlined("add-link", &theme, "+ Vínculo")
                .size(ButtonSize::Sm)
                .on_click(Self::pick_click(Pick::Link, cx));
            empty.push(add.into_any_element());
        } else {
            let action = plus("add-link", "Vincular").on_click(Self::pick_click(Pick::Link, cx));
            let mut section = self.section("Vínculos", Some(action.into_any_element()));
            for (i, text) in plain.into_iter().enumerate() {
                let link = found(text, LinkKind::Referencia);
                let which = if text.contains("dronte://") {
                    AppIcon::LinkDronte
                } else if text.contains("selachi://") {
                    AppIcon::LinkSelachi
                } else {
                    AppIcon::Note
                };
                let id = format!("link-{i}").into();
                section = section.child(self.link_row(id, which, text, link, false, cx));
            }
            out.push(section.into_any_element());
        }

        let attach = cx.listener(|app, _: &ClickEvent, _, cx| app.pick_attachment(cx));
        if attached.is_empty() {
            let add = Button::outlined("add-file", &theme, "+ Adjunto")
                .size(ButtonSize::Sm)
                .on_click(attach);
            empty.push(add.into_any_element());
        } else {
            let action = plus("add-file", "Adjuntar archivo").on_click(attach);
            let mut section = self.section("Adjuntos", Some(action.into_any_element()));
            for (i, text) in attached.into_iter().enumerate() {
                let link = found(text, LinkKind::Referencia);
                let id = format!("file-{i}").into();
                section =
                    section.child(self.link_row(id, AppIcon::Attachment, text, link, false, cx));
            }
            out.push(section.into_any_element());
        }

        if !empty.is_empty() {
            let row = div()
                .flex_none()
                .flex()
                .flex_wrap()
                .gap(px(8.0))
                .children(empty);
            out.push(row.into_any_element());
        }
        out.extend(self.picker_box(Pick::Blocker, cx));
        out.extend(self.picker_box(Pick::Link, cx));

        if !incoming.is_empty() {
            let mut from = self.section("Vinculado desde", None);
            for (i, (id, title, _)) in incoming.into_iter().enumerate() {
                from = from.child(
                    div()
                        .id(("incoming", i))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .rounded(px(6.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(c.surface_2))
                        .child(icons::icon(AppIcon::Backlinks, 13.0, c.muted))
                        .child(title)
                        .on_click(cx.listener(move |app, _: &ClickEvent, window, cx| {
                            app.open_note(&id, window, cx);
                        })),
                );
            }
            out.push(from.into_any_element());
        }
        out
    }

    pub(super) fn detail_log(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = neutral(self.theme);
        let c = theme.colors;
        let today = crate::tasks::today();
        let Some(detail) = &self.tasks.detail else {
            return div().into_any_element();
        };
        let mut section = self.section("Bitácora", None);
        if detail.task.log.is_empty() {
            section = section.child(div().text_color(c.muted).child("Sin actividad todavía"));
        }
        for entry in &detail.task.log {
            let who = if entry.actor == "usuario" {
                "Tú".to_string()
            } else {
                entry.actor.clone()
            };
            section = section.child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(theme.typography.ui_size_xs))
                            .text_color(c.muted)
                            .child(friendly::log_time(&entry.when, today)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(format!("{who}: {}", entry.text)),
                    ),
            );
        }
        // In review the field is in the banner above.
        if !model::in_review(&detail.task.status) {
            section = section.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(div().flex_1().min_w_0().child(detail.comment.clone()))
                    .child(
                        Button::secondary("task-comment", &theme, "Comentar")
                            .size(ButtonSize::Sm)
                            .on_click(
                                cx.listener(|app, _: &ClickEvent, _, cx| app.add_comment(cx)),
                            ),
                    ),
            );
        }
        section.into_any_element()
    }
}
