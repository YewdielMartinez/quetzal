//! One local day over the index, for the diary. No disk; the time zone is asked once per call.

use std::collections::BTreeSet;

use eco_journal::{local, Day, Places, Span};
use eco_tasks::{done_entry, Date, Task};

use crate::boards::BoardRecord;
use crate::model::{NoteKind, NoteRecord, RootKind};
use crate::vault::Vault;

/// A task and the local day and time it was last moved to done.
#[derive(Debug, Clone)]
pub struct DoneTask<'a> {
    pub note: &'a NoteRecord,
    pub day: Day,
    /// `HH:MM`.
    pub time: String,
}

#[derive(Debug, Default)]
pub struct DayView<'a> {
    /// Unfinished tasks due before the day; only for today.
    pub overdue: Vec<&'a NoteRecord>,
    /// Unfinished tasks due that day.
    pub due: Vec<&'a NoteRecord>,
    /// In progress or in review; only for today.
    pub active: Vec<&'a NoteRecord>,
    /// Still done, and moved there that day; oldest first.
    pub done: Vec<DoneTask<'a>>,
    /// Last modified that day, newest first. No diary files, tasks or `tablero.md`.
    pub notes: Vec<&'a NoteRecord>,
    /// Last modified that day, newest first.
    pub boards: Vec<&'a BoardRecord>,
}

fn starts_with_folder(rel: &str, folder: &str) -> bool {
    let mut rest = rel.chars().flat_map(char::to_lowercase);
    folder
        .chars()
        .flat_map(char::to_lowercase)
        .chain(['/'])
        .all(|c| rest.next() == Some(c))
}

/// Whether a path of the vault is one of the diary's own files.
fn in_diary(rel: &str, places: &Places) -> bool {
    let folder = places.folder.trim().replace('\\', "/");
    let folder = folder.trim_end_matches('/');
    if folder.is_empty() {
        // The diary is the top of the vault: only its own files are left out.
        let agents = rel.starts_with("Agentes/") && rel.ends_with(" (agentes).md");
        agents || places.day_of(rel).is_some()
    } else {
        starts_with_folder(rel, folder)
    }
}

fn done_in<'a>(note: &'a NoteRecord, task: &Task, span: &Span) -> Option<DoneTask<'a>> {
    let entry = done_entry(task).filter(|e| span.has_stamp(&e.when))?;
    let (day, time) = local(&entry.when)?;
    Some(DoneTask { note, day, time })
}

fn oldest_first(tasks: &mut [DoneTask]) {
    tasks.sort_by(|a, b| (a.day, &a.time, a.note.title()).cmp(&(b.day, &b.time, b.note.title())));
}

impl Vault {
    /// What happened on `day`, and what is waiting if it is `today`.
    pub fn day(&self, day: Day, today: Day, places: &Places) -> DayView<'_> {
        let span = Span::over(day, day);
        let date = Date {
            year: day.year(),
            month: day.month(),
            day: day.day(),
        };
        let now = day == today;
        let mut view = DayView::default();
        for note in self.notes() {
            if let Some(task) = note.task() {
                if task.status.eq_ignore_ascii_case("done") {
                    view.done.extend(done_in(note, task, &span));
                    continue;
                }
                if let Some(due) = task.due {
                    let due = (due.year, due.month, due.day);
                    let this = (date.year, date.month, date.day);
                    if due == this {
                        view.due.push(note);
                    } else if now && due < this {
                        view.overdue.push(note);
                    }
                }
                let status = task.status.as_str();
                if now
                    && (status.eq_ignore_ascii_case("in-progress")
                        || status.eq_ignore_ascii_case("review"))
                {
                    view.active.push(note);
                }
                continue;
            }
            if !span.has_time(note.mtime)
                || note.kind == NoteKind::Task
                || note.stem().eq_ignore_ascii_case("tablero")
            {
                continue;
            }
            let own = matches!(self.roots[note.root].kind, RootKind::Vault)
                && in_diary(&note.rel_path, places);
            if !own {
                view.notes.push(note);
            }
        }
        view.overdue
            .sort_by_key(|n| (n.task().and_then(|t| t.due), n.title()));
        view.due.sort_by_key(|n| n.title());
        view.active.sort_by_key(|n| n.title());
        oldest_first(&mut view.done);
        view.notes
            .sort_by(|a, b| (b.mtime, a.title()).cmp(&(a.mtime, b.title())));
        view.boards = self.boards().filter(|b| span.has_time(b.mtime)).collect();
        view.boards
            .sort_by(|a, b| (b.mtime, a.title()).cmp(&(a.mtime, b.title())));
        view
    }

    /// Tasks finished from `from` to `to`, oldest first. `project` compares without case;
    /// `personal` is the tasks without one and `None` is all of them.
    pub fn finished_tasks(&self, from: Day, to: Day, project: Option<&str>) -> Vec<DoneTask<'_>> {
        let span = Span::over(from, to);
        let wanted = project.map(str::to_lowercase);
        let mut out: Vec<DoneTask> = self
            .notes()
            .filter(|note| {
                wanted.as_ref().is_none_or(|wanted| match &note.project {
                    Some(own) => own.to_lowercase() == *wanted,
                    None => wanted == "personal",
                })
            })
            .filter_map(|note| done_in(note, note.task()?, &span))
            .collect();
        oldest_first(&mut out);
        out
    }

    /// The days that have a note of the user's in the diary folder of the vault.
    pub fn days_with_note(&self, places: &Places) -> BTreeSet<Day> {
        self.notes()
            .filter(|n| matches!(self.roots[n.root].kind, RootKind::Vault))
            .filter_map(|n| places.day_of(&n.rel_path))
            .collect()
    }
}
