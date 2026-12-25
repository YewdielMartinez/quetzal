//! What the open task's controls do: fields, review, claim, attachments, links and the date.

use std::path::{Path, PathBuf};

use eco_tasks::{Actor, NewTask, TaskError, TaskPatch};
use gpui::{AppContext as _, Context, Focusable as _, PathPromptOptions, Window};
use mk_ui::toast::Toast;
use mk_ui::{Calendar, CalendarEvent, TextFieldEvent};
use quetzal_vault::{Link, LinkTarget};

use super::detail::Picker;
use super::model;
use super::open::now;
use super::Pick;
use crate::app::QuetzalApp;

impl QuetzalApp {
    pub fn patch_detail(&mut self, patch: TaskPatch, cx: &mut Context<Self>) {
        self.tasks.menu = None;
        let Some(detail) = self.tasks.detail.as_ref().filter(|d| !d.missing) else {
            return;
        };
        self.patch_task(detail.dir.clone(), detail.id.clone(), patch, cx);
    }

    /// A new title renames the file, and the links to it with it.
    pub(crate) fn commit_title(&mut self, cx: &mut Context<Self>) {
        let Some(detail) = self.tasks.detail.as_ref().filter(|d| !d.missing) else {
            return;
        };
        let typed = detail.title.read(cx).text().trim().to_string();
        if typed.is_empty() || typed == detail.task.title {
            return;
        }
        let (field, old) = (detail.title.clone(), detail.task.clone());
        let title = crate::eco::file_stem(&typed);
        let note = self.service.as_ref().and_then(|s| {
            s.read()
                .notes()
                .find(|n| n.path() == old.path.as_path())
                .map(|n| n.id.clone())
        });
        let Some(note) = note else {
            field.update(cx, |f, cx| f.set_text(&old.title, cx));
            self.toast(Toast::warning("Espera un momento e inténtalo de nuevo"), cx);
            return;
        };
        if !self.flush_detail(cx) {
            return;
        }
        if let Some(detail) = &mut self.tasks.detail {
            detail.task.title.clone_from(&title);
        }
        field.update(cx, |f, cx| f.set_text(&title, cx));
        self.rename_note(note, title, cx);
    }

    pub fn resolve_task_conflict(&mut self, mine: bool, cx: &mut Context<Self>) {
        let Some(detail) = &mut self.tasks.detail else {
            return;
        };
        if mine {
            detail.doc.keep_mine();
            self.save_detail(cx);
        } else if let Some(text) = detail.doc.take_disk() {
            let editor = detail.editor.clone();
            editor.update(cx, |f, cx| f.set_text(&text, cx));
            self.highlight(&editor, cx);
        }
        cx.notify();
    }

    /// For a task whose file was removed: creates it again with what is on screen, or leaves.
    pub fn resolve_missing_task(
        &mut self,
        recreate: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(detail) = self.tasks.detail.take() else {
            return;
        };
        if recreate {
            let task = &detail.task;
            let new = NewTask {
                title: task.title.clone(),
                status: Some(task.status.clone()),
                priority: task.priority,
                due: task.due,
                tags: task.tags.clone(),
                plan: task.plan.clone(),
                links: task.links.clone(),
                body: detail.editor.read(cx).text().to_string(),
                ..NewTask::default()
            };
            let scope = self
                .scope_of_dir(&detail.dir)
                .map_or_else(|| model::PERSONAL.into(), |s| s.key.clone());
            self.create_tasks(scope, new, |_, _, _| {}, cx);
        }
        window.focus(&self.focus);
        cx.notify();
    }

    pub fn approve_task(&mut self, cx: &mut Context<Self>) {
        let patch = TaskPatch {
            status: Some("done".into()),
            ..TaskPatch::default()
        };
        self.patch_detail(patch, cx);
    }

    /// Sends a task in review back to the queue, with what was wrong.
    pub fn return_task(&mut self, cx: &mut Context<Self>) {
        let board = self.tasks.board();
        let Some(detail) = &self.tasks.detail else {
            return;
        };
        let (dir, id, field) = (
            detail.dir.clone(),
            detail.id.clone(),
            detail.comment.clone(),
        );
        let text = field.read(cx).text().trim().to_string();
        let status = board
            .column_of("todo")
            .or_else(|| {
                board
                    .columns
                    .iter()
                    .find(|c| !model::is_done(&c.id) && !model::in_review(&c.id))
            })
            .map_or_else(|| "todo".to_string(), |c| c.id.clone());
        let patch = TaskPatch {
            status: Some(status),
            ..TaskPatch::default()
        };
        let (job_id, job_patch) = (id.clone(), patch.clone());
        self.task_write(
            dir,
            vec![(id, patch)],
            move |store| {
                // The comment first, so whoever takes it again reads it.
                if !text.is_empty() {
                    let note = format!("Devuelta: {text}");
                    store.comment(&job_id, &note, &Actor::User, &now())?;
                }
                store
                    .update(&job_id, job_patch, &Actor::User, &board, &now())
                    .map(|t| vec![t])
            },
            move |_, _, cx| field.update(cx, |f, cx| f.set_text("", cx)),
            cx,
        );
    }

    pub fn release_task(&mut self, cx: &mut Context<Self>) {
        let Some(detail) = &self.tasks.detail else {
            return;
        };
        let (dir, id) = (detail.dir.clone(), detail.id.clone());
        self.task_write(
            dir,
            Vec::new(),
            move |store| store.release(&id, &Actor::User, &now()).map(|t| vec![t]),
            |_, _, _| {},
            cx,
        );
    }

    pub fn add_comment(&mut self, cx: &mut Context<Self>) {
        let Some(detail) = self.tasks.detail.as_ref().filter(|d| !d.missing) else {
            return;
        };
        let field = detail.comment.clone();
        let text = field.read(cx).text().trim().to_string();
        if text.is_empty() {
            return;
        }
        let (dir, id) = (detail.dir.clone(), detail.id.clone());
        self.task_write(
            dir,
            Vec::new(),
            move |store| {
                store
                    .comment(&id, &text, &Actor::User, &now())
                    .map(|t| vec![t])
            },
            move |_, _, cx| field.update(cx, |f, cx| f.set_text("", cx)),
            cx,
        );
    }

    /// Asks for files and copies them next to the task.
    pub fn pick_attachment(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Adjuntar".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                for path in paths {
                    app.attach_file(path, cx);
                }
            });
        })
        .detach();
    }

    pub fn attach_file(&mut self, source: PathBuf, cx: &mut Context<Self>) {
        let Some(detail) = self.tasks.detail.as_ref().filter(|d| !d.missing) else {
            return;
        };
        let (dir, id) = (detail.dir.clone(), detail.id.clone());
        let tasks = dir.clone();
        self.task_write(
            dir,
            Vec::new(),
            move |store| {
                let (copy, new, link) =
                    quetzal_mcp::attach_copy(&tasks, &id, &source).map_err(TaskError::Invalid)?;
                store
                    .attach(&id, &link, &Actor::User, &now())
                    .inspect_err(|_| {
                        if new {
                            // Best effort: the error is what gets reported.
                            let _ = std::fs::remove_file(&copy);
                        }
                    })
                    .map(|t| vec![t])
            },
            |app, written, cx| {
                // The copy too, so that it can be opened at once.
                let dirs = written.iter().filter_map(|t| {
                    let folder = t.path.parent()?.join("adjuntos");
                    Some(folder.join(t.id.as_str()))
                });
                let files = dirs
                    .filter_map(|d| std::fs::read_dir(d).ok())
                    .flat_map(|d| d.filter_map(Result::ok).map(|e| e.path()))
                    .collect();
                app.index_written(files, cx);
            },
            cx,
        );
    }

    /// Takes a link off the task. An attached file stays on disk.
    pub fn remove_link(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(detail) = &self.tasks.detail else {
            return;
        };
        let links = detail
            .task
            .links
            .iter()
            .filter(|l| l.as_str() != text)
            .cloned()
            .collect();
        let patch = TaskPatch {
            links: Some(links),
            ..TaskPatch::default()
        };
        self.patch_detail(patch, cx);
    }

    pub fn remove_blocker(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(detail) = &self.tasks.detail else {
            return;
        };
        let list = detail
            .task
            .blocked_by
            .iter()
            .filter(|l| l.as_str() != text)
            .cloned()
            .collect();
        let patch = TaskPatch {
            blocked_by: Some(list),
            ..TaskPatch::default()
        };
        self.patch_detail(patch, cx);
    }

    pub fn open_picker(&mut self, kind: Pick, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.new_field(
            match kind {
                Pick::Link => "Busca una nota o pega un enlace",
                Pick::Blocker => "Busca la tarea que la bloquea",
                Pick::Tag => "Escribe una etiqueta",
                Pick::Subtask => "Qué hay que hacer",
            },
            cx,
        );
        let events = cx.subscribe_in(
            &field,
            window,
            move |app, _, event, window, cx| match event {
                TextFieldEvent::Changed => cx.notify(),
                TextFieldEvent::Submit if kind == Pick::Subtask => app.add_subtask(cx),
                TextFieldEvent::Submit => {
                    let first = app.pick_choices(cx).into_iter().next();
                    if let Some((value, _)) = first {
                        app.pick(value, window, cx);
                    }
                }
                TextFieldEvent::Cancel => app.close_picker(window, cx),
                _ => {}
            },
        );
        window.focus(&field.focus_handle(cx));
        if let Some(detail) = &mut self.tasks.detail {
            detail.picker = Some(Picker {
                kind,
                field,
                _events: events,
            });
        }
        cx.notify();
    }

    pub fn close_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(detail) = &mut self.tasks.detail {
            detail.picker = None;
            window.focus(&self.focus);
            cx.notify();
        }
    }

    /// What the open search field offers: the value to write and its label.
    pub(crate) fn pick_choices(&self, cx: &gpui::App) -> Vec<(String, String)> {
        const LIMIT: usize = 8;
        let Some(detail) = &self.tasks.detail else {
            return Vec::new();
        };
        let Some(picker) = &detail.picker else {
            return Vec::new();
        };
        let query = picker.field.read(cx).text().trim().to_string();
        let lower = query.to_lowercase();
        match picker.kind {
            Pick::Subtask => Vec::new(),
            Pick::Tag => {
                let taken = |t: &str| {
                    let same = |o: &String| o.eq_ignore_ascii_case(t);
                    detail.task.tags.iter().any(same)
                };
                let typed = query.trim_start_matches('#');
                let mut known: Vec<&String> = self
                    .tasks
                    .layout
                    .items
                    .iter()
                    .flat_map(|i| &i.task.tags)
                    .filter(|t| t.to_lowercase().contains(&typed.to_lowercase()))
                    .filter(|t| !taken(t) && !t.eq_ignore_ascii_case(typed))
                    .collect();
                known.sort_by_key(|t| t.to_lowercase());
                known.dedup_by_key(|t| t.to_lowercase());
                let new = (!typed.is_empty() && !taken(typed))
                    .then(|| (typed.to_string(), format!("Añadir «{typed}»")));
                new.into_iter()
                    .chain(known.into_iter().map(|t| (t.clone(), t.clone())))
                    .take(LIMIT)
                    .collect()
            }
            Pick::Blocker => {
                self.tasks
                    .layout
                    .items
                    .iter()
                    .filter(|i| {
                        i.task.id != detail.id
                            && crate::settings::same_folder(i.dir(), &detail.dir)
                            && i.task.title.to_lowercase().contains(&lower)
                            && !detail.task.blocked_by.iter().any(|b| {
                                eco_tasks::reference_name(b) == i.task.title.to_lowercase()
                            })
                    })
                    .take(LIMIT)
                    .map(|i| (format!("[[{}]]", i.task.title), i.task.title.clone()))
                    .collect()
            }
            Pick::Link if query.contains("://") => {
                vec![(query.clone(), format!("Vincular {query}"))]
            }
            Pick::Link => {
                let Some(service) = &self.service else {
                    return Vec::new();
                };
                let vault = service.read();
                let mut found: Vec<(bool, String)> = vault
                    .notes()
                    .filter(|n| Some(&n.id) != detail.note.as_ref())
                    .filter(|n| n.title().to_lowercase().contains(&lower))
                    .map(|n| {
                        (
                            !n.title().to_lowercase().starts_with(&lower),
                            n.stem().into(),
                        )
                    })
                    .collect();
                found.sort();
                found.dedup();
                found
                    .into_iter()
                    .take(LIMIT)
                    .map(|(_, stem)| (format!("[[{stem}]]"), stem))
                    .collect()
            }
        }
    }

    pub fn pick(&mut self, value: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(detail) = &self.tasks.detail else {
            return;
        };
        let Some(kind) = detail.picker.as_ref().map(|p| p.kind) else {
            return;
        };
        let mut list = match kind {
            Pick::Link => detail.task.links.clone(),
            Pick::Blocker => detail.task.blocked_by.clone(),
            Pick::Tag => detail.task.tags.clone(),
            Pick::Subtask => return,
        };
        if !list.contains(&value) {
            list.push(value);
        }
        let patch = match kind {
            Pick::Subtask => return,
            Pick::Tag => TaskPatch {
                tags: Some(list),
                ..TaskPatch::default()
            },
            Pick::Link => TaskPatch {
                links: Some(list),
                ..TaskPatch::default()
            },
            Pick::Blocker => TaskPatch {
                blocked_by: Some(list),
                ..TaskPatch::default()
            },
        };
        self.close_picker(window, cx);
        self.patch_detail(patch, cx);
    }

    pub fn remove_tag(&mut self, tag: &str, cx: &mut Context<Self>) {
        let Some(detail) = &self.tasks.detail else {
            return;
        };
        let tags = detail
            .task
            .tags
            .iter()
            .filter(|t| t.as_str() != tag)
            .cloned()
            .collect();
        let patch = TaskPatch {
            tags: Some(tags),
            ..TaskPatch::default()
        };
        self.patch_detail(patch, cx);
    }

    /// Opens the month to choose the due date.
    pub fn open_calendar(&mut self, cx: &mut Context<Self>) {
        let theme = self.theme;
        let today = super::today();
        let date = |d: eco_tasks::Date| mk_ui::Date::new(d.year.into(), d.month, d.day);
        let Some(detail) = &self.tasks.detail else {
            return;
        };
        let current = detail.task.due.and_then(date);
        let calendar = cx.new(|cx| {
            let mut calendar = Calendar::new("task-due", theme, cx)
                .first_day(1)
                .locale("es")
                .selected(current);
            if let Some(today) = date(today) {
                calendar = calendar.with_today(today);
                calendar = calendar.with_date(current.unwrap_or(today));
            }
            calendar
        });
        let events = cx.subscribe(&calendar, |app, _, event, cx| {
            if let CalendarEvent::Selected(day) = event {
                let due = eco_tasks::Date {
                    year: day.year() as u16,
                    month: day.month(),
                    day: day.day(),
                };
                app.set_due(Some(due), cx);
            }
        });
        self.tasks.menu = None;
        if let Some(detail) = &mut self.tasks.detail {
            detail.calendar = Some((calendar, events));
        }
        cx.notify();
    }

    pub fn close_calendar(&mut self, cx: &mut Context<Self>) {
        if let Some(detail) = &mut self.tasks.detail {
            detail.calendar = None;
            cx.notify();
        }
    }

    pub fn set_due(&mut self, due: Option<eco_tasks::Date>, cx: &mut Context<Self>) {
        self.close_calendar(cx);
        let patch = TaskPatch {
            due: Some(due),
            ..TaskPatch::default()
        };
        self.patch_detail(patch, cx);
    }

    /// Where a link of the task leads.
    pub fn open_link(&mut self, link: &Link, window: &mut Window, cx: &mut Context<Self>) {
        match &link.target {
            LinkTarget::Note(id) => {
                let id = id.clone();
                self.open_note(&id, window, cx);
            }
            LinkTarget::File(path) if self.is_canvas(path) => {
                self.open_canvas(path.clone(), window, cx);
            }
            // What could run is only shown in its folder.
            LinkTarget::File(path) if runs(path) => cx.reveal_path(path),
            LinkTarget::File(path) => cx.open_with_system(path),
            LinkTarget::Uri(uri) if uri.starts_with("https://") || uri.starts_with("http://") => {
                cx.open_url(uri);
            }
            LinkTarget::Uri(uri) => self.follow_link(&format!("app:{uri}"), window, cx),
            LinkTarget::Missing => self.toast(Toast::warning("No encontrado"), cx),
        }
    }
}

/// Files the system would run rather than show.
pub fn runs(path: &Path) -> bool {
    const RUNS: [&str; 16] = [
        "exe", "com", "scr", "bat", "cmd", "ps1", "vbs", "vbe", "js", "jse", "wsf", "hta", "msi",
        "lnk", "jar", "reg",
    ];
    path.extension()
        .is_some_and(|e| RUNS.iter().any(|r| e.eq_ignore_ascii_case(r)))
}
