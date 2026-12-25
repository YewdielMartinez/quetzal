//! Linking a plan or document to notes, tasks and other plans. The link is kept beside the file,
//! so a repository's document is not touched.

use gpui::{Context, Entity, Focusable as _, Subscription, Window};
use mk_ui::{TextField, TextFieldEvent};
use quetzal_vault::{NoteId, NoteKind};

use crate::app::QuetzalApp;

const LIMIT: usize = 8;

/// The search box of "+ Vínculo".
pub struct Picker {
    pub id: NoteId,
    pub field: Entity<TextField>,
    _events: Subscription,
}

pub struct Choice {
    pub id: NoteId,
    pub title: String,
    pub kind: &'static str,
}

fn kind_label(kind: NoteKind) -> &'static str {
    match kind {
        NoteKind::Task => "Tarea",
        NoteKind::Plan => "Plan",
        NoteKind::Document => "Documento",
        _ => "Nota",
    }
}

impl QuetzalApp {
    pub fn open_link_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.tabs.active().map(|t| t.id.clone()) else {
            return;
        };
        let field = self.new_field("Buscar nota, tarea o plan", cx);
        let events = cx.subscribe_in(&field, window, |app, _, event, window, cx| match event {
            TextFieldEvent::Changed => cx.notify(),
            TextFieldEvent::Submit => {
                if let Some(first) = app.link_choices(cx).into_iter().next() {
                    app.add_review_link(&first.id, cx);
                }
            }
            TextFieldEvent::Cancel => {
                app.planning.picker = None;
                app.focus_editor(window, cx);
                cx.notify();
            }
            _ => {}
        });
        window.focus(&field.focus_handle(cx));
        self.planning.picker = Some(Picker {
            id,
            field,
            _events: events,
        });
        cx.notify();
    }

    /// What the picker offers: titles with what was typed, not linked yet.
    pub fn link_choices(&self, cx: &gpui::App) -> Vec<Choice> {
        let Some(picker) = &self.planning.picker else {
            return Vec::new();
        };
        let query = picker.field.read(cx).text().trim().to_lowercase();
        let linked: Vec<&quetzal_vault::LinkTarget> = self
            .context
            .as_ref()
            .and_then(|c| c.review.as_ref())
            .map(|r| r.links.iter().map(|l| &l.target).collect())
            .unwrap_or_default();
        self.index
            .iter()
            .filter(|e| e.id != picker.id && e.title.to_lowercase().contains(&query))
            .filter(|e| {
                !linked
                    .iter()
                    .any(|t| matches!(t, quetzal_vault::LinkTarget::Note(id) if *id == e.id))
            })
            .take(LIMIT)
            .map(|e| Choice {
                id: e.id.clone(),
                title: e.title.clone(),
                kind: kind_label(e.kind),
            })
            .collect()
    }

    pub fn add_review_link(&mut self, target: &NoteId, cx: &mut Context<Self>) {
        let Some(picker) = self.planning.picker.take() else {
            return;
        };
        let (from, target) = (picker.id, target.clone());
        self.review_write(
            move |vault| {
                let text = vault
                    .link_text(&from, &target)
                    .ok_or("hay otro archivo con el mismo nombre")?;
                vault
                    .add_review_link(&from, &text)
                    .map_err(|e| e.to_string())
            },
            |_, _| {},
            cx,
        );
    }

    pub fn remove_review_link(&mut self, text: String, cx: &mut Context<Self>) {
        let Some(id) = self.tabs.active().map(|t| t.id.clone()) else {
            return;
        };
        self.review_write(
            move |vault| {
                vault
                    .remove_review_link(&id, &text)
                    .map_err(|e| e.to_string())
            },
            |_, _| {},
            cx,
        );
    }
}
