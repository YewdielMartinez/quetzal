//! The review of the open plan or document. Only what the user does here approves anything, and
//! none of it changes the text: the state of a plan of Quetzal's own goes to its `status:`, the
//! rest to the review file beside it.

use gpui::{Context, Entity, Focusable as _, Subscription, Window};
use mk_ui::toast::Toast;
use mk_ui::{TextField, TextFieldEvent};
use quetzal_vault::{Comment, LinkKind, LinkTarget, NoteId, NoteKind, PlanStatus, Vault};

use super::model::state_of;
use crate::app::{QuetzalApp, Reference};
use crate::document::normalize;
use crate::tasks::{friendly, open::now};

/// A heading of the text, the places a comment can point at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// Its `eco_tasks::split_plan` key.
    pub key: String,
    pub level: u8,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedTask {
    pub id: NoteId,
    pub title: String,
    pub status: String,
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkRow {
    /// As stored, to remove it.
    pub text: String,
    pub label: String,
    pub target: LinkTarget,
    /// Added from this panel; the others are written in the file.
    pub removable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    pub plan: bool,
    pub status: Option<PlanStatus>,
    /// "Cambió desde tu revisión".
    pub changed: bool,
    pub read_only: bool,
    pub headings: Vec<Heading>,
    pub comments: Vec<Comment>,
    pub tasks: Vec<LinkedTask>,
    pub links: Vec<LinkRow>,
    pub incoming: Vec<Reference>,
}

impl Review {
    pub fn done(&self) -> usize {
        self.tasks.iter().filter(|t| t.done).count()
    }

    /// The comments about `heading`; `None` asks for the ones about the whole text.
    pub fn about<'a>(&'a self, heading: Option<&'a str>) -> impl Iterator<Item = &'a Comment> {
        self.comments
            .iter()
            .filter(move |c| c.heading.as_deref() == heading)
    }

    /// Comments whose heading is gone: "Sin ubicar".
    pub fn unplaced(&self) -> impl Iterator<Item = &Comment> {
        self.comments.iter().filter(|c| {
            c.heading
                .as_ref()
                .is_some_and(|key| !self.headings.iter().any(|h| &h.key == key))
        })
    }
}

pub fn headings_of(body: &str) -> Vec<Heading> {
    eco_tasks::split_plan(body)
        .into_iter()
        .filter_map(|item| match item.kind {
            eco_tasks::PlanItemKind::Heading(level) => Some(Heading {
                key: item.key,
                level,
                text: item.text,
            }),
            eco_tasks::PlanItemKind::Checkbox { .. } => None,
        })
        .collect()
}

fn status_name(board: &eco_tasks::Board, status: &str) -> String {
    let column = board.columns.iter().find(|c| c.id == status);
    column.map_or_else(|| status.to_string(), |c| c.title.clone())
}

fn link_label(vault: &Vault, text: &str, target: &LinkTarget) -> String {
    match target {
        LinkTarget::Note(id) => vault.get(id).map(|n| n.title().to_string()),
        LinkTarget::Uri(uri) => friendly::dronte_name(uri).map(|(name, _)| name),
        _ => None,
    }
    .unwrap_or_else(|| {
        let text = text.trim();
        text.trim_start_matches("[[")
            .trim_end_matches("]]")
            .to_string()
    })
}

/// What the panel says about a plan or document; `None` for any other note.
pub fn describe(vault: &Vault, id: &NoteId) -> Option<Review> {
    let note = vault.get(id)?;
    let plan = note.kind == NoteKind::Plan;
    if !plan && note.kind != NoteKind::Document {
        return None;
    }
    let (status, changed) = state_of(vault, note);
    let tasks = vault.plan_tasks().remove(id).unwrap_or_default();
    // Each project's board, read once.
    let mut boards = std::collections::HashMap::new();
    let tasks = tasks
        .into_iter()
        .filter_map(|id| {
            let record = vault.get(&id)?;
            let task = record.task()?;
            let board = boards
                .entry(vault.project_folder(record.root))
                .or_insert_with(|| vault.task_board(record.root));
            Some(LinkedTask {
                title: task.title.clone(),
                status: status_name(board, &task.status),
                done: task.status == "done",
                id,
            })
        })
        .collect();
    let stored = vault.review_links(id);
    let links = vault
        .links_of(id)
        .into_iter()
        .filter(|l| l.kind != LinkKind::Enlaza)
        .map(|l| LinkRow {
            label: link_label(vault, &l.text, &l.target),
            removable: stored.contains(&l.text),
            text: l.text,
            target: l.target,
        })
        .collect();
    let mut incoming: Vec<Reference> = vault
        .linked_from(id)
        .into_iter()
        // Its tasks have their own section.
        .filter(|i| i.kind != LinkKind::PerteneceA)
        .filter_map(|i| {
            Some(Reference {
                title: vault.get(&i.from)?.title().to_string(),
                text: None,
                id: i.from,
            })
        })
        .collect();
    incoming.dedup_by(|a, b| a.id == b.id);
    Some(Review {
        plan,
        status,
        changed,
        read_only: vault.roots().get(note.root).is_none_or(|r| r.read_only),
        headings: headings_of(note.body()),
        comments: vault.comments(id),
        tasks,
        links,
        incoming,
    })
}

/// The box where the user writes a comment.
pub struct Form {
    /// The note it is about; hidden while another one is open.
    pub id: NoteId,
    pub field: Entity<TextField>,
    /// "Pedir cambios": sending also sets the state.
    pub changes: bool,
    /// Key and text of the heading commented on.
    pub heading: Option<(String, String)>,
    _events: Subscription,
}

/// Sets the state of what the user is looking at. `seen` is the text on screen: a decision is
/// never recorded over a text that changed underneath.
fn decide(vault: &mut Vault, id: &NoteId, status: PlanStatus, seen: &str) -> Result<(), String> {
    let note = vault.get(id).ok_or("El archivo ya no existe")?;
    let path = note.path().to_path_buf();
    if vault.roots().get(note.root).is_none_or(|r| r.read_only) {
        return Err("Esa carpeta es de solo lectura".into());
    }
    vault.apply_changes(std::slice::from_ref(&path));
    let note = vault.get(id).ok_or("El archivo ya no existe")?;
    if normalize(note.body()).trim_end() != normalize(seen).trim_end() {
        return Err("El texto cambió. Revísalo y vuelve a decidir".into());
    }
    if note.kind == NoteKind::Plan && !vault.is_repo_document(id) {
        eco_tasks::Plan::update(&path, Some(status), None, &eco_tasks::Actor::User)
            .map_err(|e| e.to_string())?;
        vault.apply_changes(&[path]);
    }
    vault
        .set_review(id, Some(status), &now())
        .map_err(|e| e.to_string())
}

impl QuetzalApp {
    /// The open note's id and text, when it can be decided on.
    fn reviewed_tab(&mut self, cx: &mut Context<Self>) -> Option<(NoteId, String)> {
        let tab = self.tabs.active()?;
        if tab.missing || tab.doc.in_conflict() {
            self.toast(
                Toast::warning("Resuelve primero los cambios sin guardar"),
                cx,
            );
            return None;
        }
        let found = (tab.id.clone(), tab.editor.read(cx).text().to_string());
        // Writes run in order: the text is on disk before the decision.
        self.save_active(cx);
        Some(found)
    }

    /// Runs a change of the review on the writer thread; `done` runs when it worked.
    pub(super) fn review_write(
        &mut self,
        job: impl FnOnce(&mut Vault) -> Result<(), String> + Send + 'static,
        done: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let result = service.submit(job);
        cx.spawn(async move |this, cx| {
            let result = result.await;
            let _ = this.update(cx, |app, cx| {
                match result {
                    Ok(Ok(())) => done(app, cx),
                    Ok(Err(e)) => app.toast(Toast::error(format!("No se pudo guardar: {e}")), cx),
                    Err(_) => app.toast(Toast::error("No se pudo guardar"), cx),
                }
                app.after_write(cx);
            });
        })
        .detach();
    }

    /// The user's decision on the open plan or document.
    pub fn set_review_state(&mut self, status: PlanStatus, cx: &mut Context<Self>) {
        self.tasks.menu = None;
        let Some((id, seen)) = self.reviewed_tab(cx) else {
            return;
        };
        self.review_write(
            move |vault| decide(vault, &id, status, &seen),
            |_, _| {},
            cx,
        );
    }

    /// Opens the comment box: for a comment, or to ask for changes.
    pub fn open_comment(&mut self, changes: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.tabs.active().map(|t| t.id.clone()) else {
            return;
        };
        let placeholder = if changes {
            "Qué hay que cambiar (opcional)"
        } else {
            "Escribe tu comentario"
        };
        // What was already typed about this note stays.
        let kept = self.planning.form.take().filter(|f| f.id == id);
        let text = kept
            .as_ref()
            .map(|f| f.field.read(cx).text().to_string())
            .unwrap_or_default();
        let heading = kept.and_then(|f| f.heading);
        let field = self.new_field(placeholder, cx);
        field.update(cx, |f, cx| f.set_text(&text, cx));
        let events = cx.subscribe_in(&field, window, |app, _, event, window, cx| match event {
            TextFieldEvent::Submit => app.send_comment(cx),
            TextFieldEvent::Cancel => app.close_comment(window, cx),
            _ => {}
        });
        window.focus(&field.focus_handle(cx));
        self.planning.form = Some(Form {
            id,
            field,
            changes,
            heading,
            _events: events,
        });
        cx.notify();
    }

    pub fn close_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.planning.form = None;
        self.tasks.menu = None;
        self.focus_editor(window, cx);
        cx.notify();
    }

    pub fn comment_on(&mut self, heading: Option<(String, String)>, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.planning.form {
            form.heading = heading;
        }
        self.tasks.menu = None;
        cx.notify();
    }

    /// Sends the comment box. With "Pedir cambios" the comment is optional.
    pub fn send_comment(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &self.planning.form else {
            return;
        };
        let (changes, heading) = (form.changes, form.heading.clone());
        let text = form.field.read(cx).text().trim().to_string();
        if !changes && text.is_empty() {
            return;
        }
        let Some((id, seen)) = self.reviewed_tab(cx) else {
            return;
        };
        if self.planning.form.as_ref().is_none_or(|f| f.id != id) {
            return;
        }
        self.review_write(
            move |vault| {
                if changes {
                    decide(vault, &id, PlanStatus::ChangesRequested, &seen)?;
                }
                if text.is_empty() {
                    return Ok(());
                }
                let heading = heading.as_ref().map(|(k, t)| (k.as_str(), t.as_str()));
                vault
                    .add_comment(&id, heading, &text, &now())
                    .map_err(|e| e.to_string())
            },
            // Only once it is written: a failure keeps what was typed.
            |app, _| app.planning.form = None,
            cx,
        );
    }

    pub fn remove_comment(&mut self, comment: u64, cx: &mut Context<Self>) {
        let Some(id) = self.tabs.active().map(|t| t.id.clone()) else {
            return;
        };
        self.review_write(
            move |vault| {
                vault
                    .remove_comment(&id, comment)
                    .map_err(|e| e.to_string())
            },
            |_, _| {},
            cx,
        );
    }

    /// Puts the caret on the heading a comment is about.
    pub fn go_to_heading(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.tabs.active().map(|t| t.editor.clone()) else {
            return;
        };
        let text = editor.read(cx).text().to_string();
        let found = eco_tasks::split_plan(&text)
            .into_iter()
            .find(|i| i.key == key);
        let Some(item) = found else {
            return;
        };
        let at: usize = text
            .split_inclusive('\n')
            .take(item.line)
            .map(str::len)
            .sum();
        self.planning.sheet = false;
        editor.update(cx, |field, cx| field.set_caret(at, cx));
        window.focus(&editor.focus_handle(cx));
        cx.notify();
    }
}
