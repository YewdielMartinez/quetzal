//! "Dividir en tareas": the headings and `- [ ]` items of a plan (outside code blocks) as tasks,
//! shown to the user before anything is created.
//!
//! **Recognising a task already created.** Each task keeps in `plan-key` the key
//! `eco_tasks::split_plan` gave its item: the kind, its text without case and extra spaces, and
//! how many equal ones come before. An item is "Ya creada" when a task of this plan has that key,
//! so renaming the task, ticking the item or moving lines changes nothing. A task of the plan
//! whose title equals the item's text counts too: one made by hand, or an item reworded back.
//! Rewording an item of the plan makes it a new item.

use std::collections::HashSet;
use std::path::PathBuf;

use eco_tasks::{reference_name, Actor, NewTask, PlanItemKind, TaskError};
use gpui::{Context, Entity, Window};
use mk_ui::toast::Toast;
use mk_ui::TextField;
use quetzal_vault::{NoteId, NoteKind, RootKind, Vault};

use crate::app::QuetzalApp;
use crate::tasks::load::{project_id, scope_key};
use crate::tasks::model::PERSONAL;
use crate::tasks::open::{checked_dir, now};

/// How many tasks one go creates.
pub const MAX_TASKS: usize = 50;

/// An item of the plan as the preview offers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub key: String,
    /// The proposed title: the item's text without Markdown marks.
    pub title: String,
    pub heading: bool,
    /// Ticked in the plan.
    pub done: bool,
    /// "Ya creada".
    pub created: bool,
}

impl Candidate {
    /// Checked when the preview opens: the pending boxes, or every section of a plan without.
    fn suggested(&self, boxes: bool) -> bool {
        !self.created && !self.done && (self.heading != boxes)
    }
}

/// `text` without the marks someone who does not know Markdown would not want in a title.
pub(crate) fn plain(text: &str) -> String {
    let mut out = text.replace("**", "").replace("~~", "").replace(['`'], "");
    while let Some(mid) = out.find("](") {
        let (Some(open), Some(close)) = (out[..mid].rfind('['), out[mid..].find(')')) else {
            break;
        };
        let label = out[open + 1..mid].to_string();
        out.replace_range(open..=mid + close, &label);
    }
    out.replace("[[", "").replace("]]", "").trim().to_string()
}

fn fold(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// The items of `body`, marking the ones that are `tasks` of the plan already (their `plan-key`
/// and title).
pub fn candidates(body: &str, tasks: &[(Option<String>, String)]) -> Vec<Candidate> {
    let keys: HashSet<&str> = tasks.iter().filter_map(|t| t.0.as_deref()).collect();
    let titles: HashSet<String> = tasks.iter().map(|t| fold(&t.1)).collect();
    eco_tasks::split_plan(body)
        .into_iter()
        .filter_map(|item| {
            let title = plain(&item.text);
            let (heading, done) = match item.kind {
                PlanItemKind::Heading(_) => (true, false),
                PlanItemKind::Checkbox { done } => (false, done),
            };
            (!title.is_empty()).then(|| Candidate {
                created: keys.contains(item.key.as_str()) || titles.contains(&fold(&title)),
                key: item.key,
                title,
                heading,
                done,
            })
        })
        .collect()
}

/// Where the tasks of a plan go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// As the task views name it.
    pub scope: String,
    pub name: String,
    pub project: Option<PathBuf>,
    pub dir: PathBuf,
    /// What their `plan:` says so that it leads to this plan.
    pub link: String,
}

/// The project of the plan's folder, else the one its `project:` names, else the vault.
pub fn place_of(vault: &Vault, vault_dir: &std::path::Path, id: &NoteId) -> Option<Place> {
    let note = vault.get(id)?;
    let folder = vault.project_folder(note.root);
    let wanted = note.front("project");
    let found = vault.roots().iter().enumerate().find_map(|(index, root)| {
        let RootKind::SelachiProject { name } = &root.kind else {
            return None;
        };
        let project = vault.project_folder(index)?;
        let same = match folder {
            Some(folder) => crate::settings::same_folder(folder, project),
            None => wanted.is_some_and(|w| {
                name.eq_ignore_ascii_case(w) || project_id(project).as_deref() == Some(w)
            }),
        };
        same.then(|| (index, name.clone(), project.to_path_buf()))
    });
    Some(match found {
        Some((root, name, project)) => Place {
            scope: scope_key(&project),
            name,
            dir: project.join(".selachi").join("notes").join("tareas"),
            project: Some(project),
            link: vault.link_text_in(root, id)?,
        },
        None => Place {
            scope: PERSONAL.into(),
            name: "Personal".into(),
            project: None,
            dir: vault_dir.join("Tareas"),
            link: vault.link_text_in(0, id)?,
        },
    })
}

pub struct Item {
    pub candidate: Candidate,
    pub checked: bool,
    pub field: Entity<TextField>,
}

/// The preview on screen.
pub struct Split {
    pub title: String,
    pub place: Place,
    pub items: Vec<Item>,
    pub busy: bool,
    /// What went wrong, and what was created anyway.
    pub error: Option<String>,
}

impl Split {
    pub fn chosen(&self) -> usize {
        self.items.iter().filter(|i| i.checked).count()
    }
}

struct Failure {
    error: String,
    created: Vec<String>,
}

impl QuetzalApp {
    /// Opens the preview of the plan on screen. Nothing is written.
    pub fn open_split(&mut self, cx: &mut Context<Self>) {
        let (Some(service), Some(tab)) = (&self.service, self.tabs.active()) else {
            return;
        };
        let body = tab.editor.read(cx).text().to_string();
        let (id, title) = (tab.id.clone(), tab.title.clone());
        let (found, place) = {
            let vault = service.read();
            if vault.get(&id).is_none_or(|n| n.kind != NoteKind::Plan) {
                return;
            }
            let tasks: Vec<(Option<String>, String)> = vault
                .plan_tasks()
                .remove(&id)
                .unwrap_or_default()
                .iter()
                .filter_map(|t| vault.get(t)?.task())
                .map(|t| (t.plan_key.clone(), t.title.clone()))
                .collect();
            (
                candidates(&body, &tasks),
                place_of(&vault, &self.vault_dir, &id),
            )
        };
        let Some(place) = place else {
            self.toast(
                Toast::warning("Hay otro archivo con el mismo nombre; renombra este plan"),
                cx,
            );
            return;
        };
        if found.is_empty() {
            self.toast(
                Toast::info("El plan no tiene títulos ni casillas que convertir"),
                cx,
            );
            return;
        }
        // The text is on disk before its tasks point at it.
        self.save_active(cx);
        let boxes = found.iter().any(|c| !c.heading);
        let mut left = MAX_TASKS;
        let items = found
            .into_iter()
            .map(|candidate| {
                let checked = candidate.suggested(boxes) && left > 0;
                left -= usize::from(checked);
                let field = self.new_field("Título de la tarea", cx);
                field.update(cx, |f, cx| f.set_text(&candidate.title, cx));
                Item {
                    candidate,
                    checked,
                    field,
                }
            })
            .collect();
        self.planning.split = Some(Split {
            title,
            place,
            items,
            busy: false,
            error: None,
        });
        cx.notify();
    }

    pub fn close_split(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let open = self.planning.split.take().is_some();
        if open {
            self.focus_editor(window, cx);
            cx.notify();
        }
        open
    }

    pub fn check_split(&mut self, index: usize, checked: bool, cx: &mut Context<Self>) {
        let Some(split) = &mut self.planning.split else {
            return;
        };
        let full = checked && split.chosen() >= MAX_TASKS;
        if let Some(item) = split.items.get_mut(index) {
            item.checked = checked && !full && !item.candidate.created;
        }
        split.error = full.then(|| format!("Se crean como máximo {MAX_TASKS} tareas de una vez"));
        cx.notify();
    }

    /// Creates the checked items, all or none.
    pub fn confirm_split(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(split) = &mut self.planning.split else {
            return;
        };
        if split.busy {
            return;
        }
        let new: Vec<NewTask> = split
            .items
            .iter()
            .filter(|i| i.checked)
            .map(|i| NewTask {
                title: i.field.read(cx).text().trim().to_string(),
                plan: Some(split.place.link.clone()),
                plan_key: Some(i.candidate.key.clone()),
                ..NewTask::default()
            })
            .collect();
        if new.is_empty() {
            return;
        }
        if new.iter().any(|t| t.title.is_empty()) {
            split.error = Some("Hay una tarea sin título".into());
            cx.notify();
            return;
        }
        split.busy = true;
        split.error = None;
        let place = split.place.clone();
        let vault_dir = self.vault_dir.clone();
        let dir = place.dir.clone();
        let done = self.tasks.writers.run(&dir, move |store| {
            let plan = reference_name(&place.link);
            let keys = || -> HashSet<String> {
                let tasks = store.list().tasks.into_iter();
                tasks
                    .filter(|t| t.plan.as_deref().map(reference_name).as_ref() == Some(&plan))
                    .filter_map(|t| t.plan_key)
                    .collect()
            };
            // Another writer may have created some since the preview.
            let have = keys();
            let new: Vec<NewTask> = new
                .into_iter()
                .filter(|t| t.plan_key.as_ref().is_none_or(|k| !have.contains(k)))
                .collect();
            let asked: Vec<(Option<String>, String)> = new
                .iter()
                .map(|t| (t.plan_key.clone(), t.title.clone()))
                .collect();
            let written = checked_dir(&vault_dir, place.project.as_deref())
                .map_err(TaskError::Invalid)
                .and_then(|_| {
                    if let Some(project) = &place.project {
                        quetzal_mcp::ensure_project_id(project, &place.name);
                    }
                    store.create(new, &Actor::User, &now())
                });
            written.map_err(|e| {
                let now = keys();
                let created = asked
                    .into_iter()
                    .filter(|(k, _)| k.as_ref().is_some_and(|k| now.contains(k)))
                    .map(|(_, title)| title)
                    .collect();
                Failure {
                    error: e.to_string(),
                    created,
                }
            })
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = done.await;
            let _ = this.update_in(cx, |app, window, cx| match result {
                Ok(Ok(written)) => {
                    app.close_split(window, cx);
                    let text = match written.len() {
                        1 => "1 tarea creada".to_string(),
                        n => format!("{n} tareas creadas"),
                    };
                    app.toast(Toast::success(text), cx);
                    app.take_written(&written);
                    app.index_written(written.iter().map(|t| t.path.clone()).collect(), cx);
                }
                Ok(Err(failure)) => {
                    let created = if failure.created.is_empty() {
                        "No se creó ninguna.".to_string()
                    } else {
                        format!("Se crearon: {}.", failure.created.join(", "))
                    };
                    app.split_failed(format!("{}. {created}", failure.error), cx);
                }
                Err(_) => app.split_failed("No se pudo guardar".into(), cx),
            });
        })
        .detach();
        cx.notify();
    }

    fn split_failed(&mut self, message: String, cx: &mut Context<Self>) {
        if let Some(split) = &mut self.planning.split {
            split.busy = false;
            split.error = Some(message);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = "# Plan\n## Pasos\n- [ ] Crear **tabla**\n- [x] Hecho\n- [ ] Repetido\n- [ ] Repetido\n~~~\n- [ ] dentro\n## tampoco\n~~~\n";

    #[test]
    fn items_of_a_plan_and_the_ones_already_created() {
        let all = candidates(BODY, &[]);
        let titles: Vec<&str> = all.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Plan",
                "Pasos",
                "Crear tabla",
                "Hecho",
                "Repetido",
                "Repetido"
            ]
        );
        let suggested: Vec<bool> = all.iter().map(|c| c.suggested(true)).collect();
        assert_eq!(suggested, [false, false, true, false, true, true]);
        // By key, whatever the task is called now; by title, for one made by hand. A repeated
        // line is told apart by its place among equals.
        let tasks = [
            (Some(all[2].key.clone()), "Otro nombre".to_string()),
            (Some(all[5].key.clone()), "x".to_string()),
            (None, "  pasos ".to_string()),
        ];
        let created: Vec<bool> = candidates(BODY, &tasks).iter().map(|c| c.created).collect();
        assert_eq!(created, [false, true, true, false, false, true]);
        // Ticking and moving an item keeps it.
        let moved = "- [x] Crear **tabla**\n\n## Otra\n";
        assert!(candidates(moved, &tasks)[0].created);
    }
}
