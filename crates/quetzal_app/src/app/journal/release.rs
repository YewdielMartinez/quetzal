//! "Resumen de versión": a note in `Versiones/` with what was done for one project in a range of
//! days. No AI: what agents logged, the finished tasks and, if asked, the commits.

use std::collections::{HashMap, HashSet};

use eco_journal::{parse_agents, release, Commit, Day, Finished, Line, Places};
use gpui::{AppContext as _, Context, Entity, Focusable as _, Subscription, Task, Window};
use mk_ui::{TextField, TextFieldEvent};
use quetzal_vault::{ProjectRef, Vault};

use super::{git, repositories, system_day};
use crate::app::{Dialog, QuetzalApp};

const FOLDER: &str = "Versiones";
pub const PERSONAL: &str = "Personal";
/// Most commits in one summary.
const MAX_COMMITS: usize = 200;
const NOTHING: &str = "No hay nada que anotar en ese periodo.";
const TAKEN: &str = "Ya hay una nota con ese nombre";

pub struct Project {
    pub name: String,
    /// The `to` of its latest summary.
    summarized: Option<Day>,
}

impl Project {
    /// The day after the last summary, or 30 days ago.
    fn since(&self, today: Day) -> Day {
        match self.summarized {
            Some(to) => to.next(),
            None => (0..30).fold(today, |day, _| day.prev()),
        }
    }
}

/// The dialog.
pub struct Release {
    pub projects: Vec<Project>,
    pub project: usize,
    pub from: Entity<TextField>,
    pub to: Entity<TextField>,
    pub version: Entity<TextField>,
    pub commits: bool,
    /// The paths of the summaries there are, lowercase.
    existing: HashSet<String>,
    /// What the last attempt said.
    pub error: Option<String>,
    pub busy: bool,
    _events: Vec<Subscription>,
    task: Option<Task<()>>,
}

impl Release {
    pub fn project_name(&self) -> &str {
        self.projects
            .get(self.project)
            .map_or(PERSONAL, |p| &p.name)
    }

    pub fn is_personal(&self) -> bool {
        self.project + 1 == self.projects.len()
    }

    /// The note that will be made, relative to the vault; `None` until there is a version.
    pub fn file(&self, cx: &gpui::App) -> Option<String> {
        let version = self.version.read(cx).text().trim().to_string();
        if version.is_empty() {
            return None;
        }
        let name = eco_notes::sanitize_name(&format!("{} {version}", self.project_name()))?;
        Some(format!("{FOLDER}/{name}.md"))
    }

    fn range(&self, cx: &gpui::App) -> Result<(Day, Day), String> {
        let day = |field: &Entity<TextField>| {
            Day::parse_iso(field.read(cx).text().trim())
                .ok_or_else(|| "Las fechas van como 2026-12-24".to_string())
        };
        let (from, to) = (day(&self.from)?, day(&self.to)?);
        if from > to {
            return Err("«Desde» es posterior a «Hasta»".into());
        }
        Ok((from, to))
    }

    /// What keeps the note from being made, to say while the user types.
    pub fn problem(&self, cx: &gpui::App) -> Option<String> {
        if let Err(e) = self.range(cx) {
            return Some(e);
        }
        if self.version.read(cx).is_blank() {
            return None;
        }
        match self.file(cx) {
            None => Some("Ese nombre no sirve como archivo".into()),
            Some(file) => self
                .existing
                .contains(&file.to_lowercase())
                .then(|| TAKEN.into()),
        }
    }
}

struct Found {
    projects: Vec<Project>,
    existing: HashSet<String>,
}

fn front<'a>(fields: &'a [(String, String)], key: &str) -> Option<&'a str> {
    fields
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(key))
        .map(|(_, v)| v.trim())
}

/// The mounted projects and "Personal", with what `Versiones/` says of each.
fn survey(vault: &Vault) -> Found {
    let mut existing = HashSet::new();
    let mut last: HashMap<String, Day> = HashMap::new();
    for note in vault.notes().filter(|n| n.root == 0) {
        let rel = note.rel_path.to_lowercase();
        if !rel.starts_with("versiones/") {
            continue;
        }
        existing.insert(rel);
        let project = front(&note.front_matter, "project");
        let to = front(&note.front_matter, "to").and_then(Day::parse_iso);
        if let Some((project, to)) = project.zip(to) {
            let day = last.entry(project.to_lowercase()).or_insert(to);
            *day = to.max(*day);
        }
    }
    let mut names: Vec<String> = Vec::new();
    for project in vault.mounted_projects() {
        if !names.iter().any(|n| n.eq_ignore_ascii_case(&project.name)) {
            names.push(project.name);
        }
    }
    names.sort_by_key(|n| n.to_lowercase());
    names.push(PERSONAL.into());
    let projects = names
        .into_iter()
        .map(|name| Project {
            summarized: last.get(&name.to_lowercase()).copied(),
            name,
        })
        .collect();
    Found { projects, existing }
}

/// What agents logged for `project` from `from` to `to`, oldest day first.
fn logged(vault: &Vault, places: &Places, from: Day, to: Day, project: &str) -> Vec<Line> {
    let sample = places.agents(from);
    let folder = sample.rsplit_once('/').map_or("", |(folder, _)| folder);
    let wanted = project.to_lowercase();
    let mut days: Vec<(Day, &str)> = vault
        .notes()
        .filter(|n| n.root == 0)
        .filter_map(|n| {
            let name = n.rel_path.get(folder.len() + 1..)?;
            let day = Day::parse_iso(name.get(..10)?)?;
            let own = places.agents(day).eq_ignore_ascii_case(&n.rel_path);
            (own && day >= from && day <= to).then(|| (day, n.body()))
        })
        .collect();
    days.sort_by_key(|d| d.0);
    days.into_iter()
        .flat_map(|(_, body)| parse_agents(body))
        .filter(|section| section.project.to_lowercase() == wanted)
        .flat_map(|section| section.lines)
        .collect()
}

/// What a summary is made of, gathered off the UI thread.
struct Gathered {
    lines: Vec<Line>,
    finished: Vec<Finished>,
    projects: Vec<ProjectRef>,
}

fn gather(vault: &Vault, places: &Places, from: Day, to: Day, project: &str) -> Gathered {
    let finished = vault
        .finished_tasks(from, to, Some(project))
        .into_iter()
        .map(|d| Finished {
            title: d.note.title().to_string(),
        })
        .collect();
    let projects = vault
        .mounted_projects()
        .into_iter()
        .filter(|p| p.name.eq_ignore_ascii_case(project))
        .collect();
    Gathered {
        lines: logged(vault, places, from, to, project),
        finished,
        projects,
    }
}

/// One `git log` per repository. Blocks.
fn commits(projects: Vec<ProjectRef>, from: Day, to: Day) -> Result<Vec<Commit>, String> {
    let mut out = Vec::new();
    for repo in repositories(projects) {
        let found = git::log_range(&repo.tree, from, to, MAX_COMMITS - out.len())
            .map_err(|_| format!("No se pudo leer git en {}. Quita los commits", repo.name))?;
        out.extend(found.into_iter().map(|c| Commit { subject: c.subject }));
        if out.len() >= MAX_COMMITS {
            break;
        }
    }
    Ok(out)
}

/// The front matter and the body of what [`release`] wrote.
fn split_front(text: &str) -> (Vec<(&str, &str)>, &str) {
    let split = text
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"));
    let Some((front, body)) = split else {
        return (Vec::new(), text);
    };
    let front = front.lines().filter_map(|l| l.split_once(": ")).collect();
    (front, body)
}

impl QuetzalApp {
    /// Reads the projects and the summaries there are, then shows the dialog.
    pub fn ask_release(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(service) = &self.service else {
            return;
        };
        let shared = service.shared();
        let note = self.tabs.active().map(|t| t.id.clone());
        let work = cx.background_spawn(async move {
            let vault = crate::service::read(&shared);
            let project = note.and_then(|id| vault.get(&id)?.project.clone());
            (survey(&vault), project)
        });
        cx.spawn_in(window, async move |this, cx| {
            let (found, project) = work.await;
            // A failed update means the window is gone.
            let _ = this.update_in(cx, |app, window, cx| {
                app.show_release(found, project, window, cx)
            });
        })
        .detach();
    }

    fn show_release(
        &mut self,
        found: Found,
        current: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.modal() || self.capture.is_some() {
            return;
        }
        let project = current
            .and_then(|name| {
                found
                    .projects
                    .iter()
                    .position(|p| p.name.eq_ignore_ascii_case(&name))
            })
            .unwrap_or(0);
        let today = system_day();
        let since = found
            .projects
            .get(project)
            .map_or(today, |p| p.since(today));
        let mut events = Vec::new();
        let mut field = |app: &mut Self, hint: &str, text: String| {
            let field = app.new_field(hint, cx);
            field.update(cx, |f, cx| f.set_text(&text, cx));
            events.push(
                cx.subscribe_in(&field, window, |app, _, event, window, cx| match event {
                    TextFieldEvent::Submit => app.confirm_dialog(window, cx),
                    TextFieldEvent::Cancel => app.close_dialog(window, cx),
                    TextFieldEvent::Changed => {
                        if let Some(Dialog::Release(state)) = &mut app.dialog {
                            state.error = None;
                            cx.notify();
                        }
                    }
                    _ => {}
                }),
            );
            field
        };
        let from = field(self, "Desde", since.iso());
        let to = field(self, "Hasta", today.iso());
        let version = field(self, "1.2.0", String::new());
        window.focus(&version.focus_handle(cx));
        self.typing.focus_dialog = true;
        self.dialog = Some(Dialog::Release(Box::new(Release {
            projects: found.projects,
            project,
            from,
            to,
            version,
            commits: false,
            existing: found.existing,
            error: None,
            busy: false,
            _events: events,
            task: None,
        })));
        cx.notify();
    }

    /// Another project: "Desde" follows its own summaries, unless it was typed.
    pub fn release_project(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(Dialog::Release(state)) = &mut self.dialog else {
            return;
        };
        if index >= state.projects.len() || state.busy {
            return;
        }
        let today = system_day();
        let proposed = state.projects[state.project].since(today).iso();
        state.project = index;
        state.error = None;
        if state.from.read(cx).text() == proposed {
            let since = state.projects[index].since(today).iso();
            state.from.update(cx, |f, cx| f.set_text(&since, cx));
        }
        cx.notify();
    }

    pub fn release_commits(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(Dialog::Release(state)) = &mut self.dialog {
            state.commits = on;
            state.error = None;
            cx.notify();
        }
    }

    /// "Crear": the dialog stays until the note is written.
    pub(crate) fn make_release(
        &mut self,
        mut state: Box<Release>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let problem = state.problem(cx);
        let (file, range) = (state.file(cx), state.range(cx));
        let (Some(file), Ok((from, to)), None, false) = (file, range, &problem, state.busy) else {
            if state.version.read(cx).is_blank() {
                state.error = Some("Escribe la versión".into());
            }
            self.dialog = Some(Dialog::Release(state));
            cx.notify();
            return;
        };
        let project = state.project_name().to_string();
        let version = state.version.read(cx).text().trim().to_string();
        let with_commits = state.commits && !state.is_personal();
        let places = self.diary().journal;
        let shared = service.shared();
        let name = project.clone();
        let text = cx.background_spawn(async move {
            // The lock is gone before git is asked.
            let found = gather(&crate::service::read(&shared), &places, from, to, &name);
            let commits = if with_commits {
                commits(found.projects, from, to)?
            } else {
                Vec::new()
            };
            let text = release(
                &name,
                &version,
                from,
                to,
                &found.lines,
                &found.finished,
                &commits,
            );
            let (_, body) = split_front(&text);
            if !body.contains("\n## ") {
                return Err(NOTHING.to_string());
            }
            Ok(text)
        });
        state.busy = true;
        state.error = None;
        state.task = Some(cx.spawn_in(window, async move |this, cx| {
            let written = match text.await {
                Ok(text) => service
                    .submit(move |vault| {
                        let (front, body) = split_front(&text);
                        vault
                            .create_note(0, &file, "", &front, body)
                            .map_err(|e| match e {
                                quetzal_vault::VaultError::Exists(_) => TAKEN.to_string(),
                                e => format!("No se pudo crear: {e}"),
                            })
                    })
                    .await
                    .unwrap_or_else(|_| Err("El hilo de escritura terminó".into())),
                Err(e) => Err(e),
            };
            // A failed update means the window is gone.
            let _ = this.update_in(cx, |app, window, cx| match written {
                Ok(id) => {
                    if matches!(app.dialog, Some(Dialog::Release(_))) {
                        app.dialog = None;
                    }
                    app.after_write(cx);
                    app.open_note(&id, window, cx);
                }
                Err(e) => match &mut app.dialog {
                    Some(Dialog::Release(state)) => {
                        state.busy = false;
                        state.error = Some(e);
                        cx.notify();
                    }
                    _ => app.notify_user(e, cx),
                },
            });
        }));
        self.dialog = Some(Dialog::Release(state));
        cx.notify();
    }
}
