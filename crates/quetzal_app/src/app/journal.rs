//! The diary: one note per day, the panel of what happened that day and the calendar. Looking
//! at a day writes nothing; the panel is computed off the UI thread, and only while it shows.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use eco_journal::{parse_agents, Day, Places, Section as AgentSection};
use gpui::{AppContext as _, Context, Task, Window};
use mk_ui::dates::{month_name_short, Date};
use quetzal_vault::{NoteId, NoteRecord, ProjectRef, Vault};

use super::QuetzalApp;
use crate::service;
use crate::settings::{Settings, View};
use crate::templates;

mod capture;
mod carry;
mod git;
mod release;
#[cfg(test)]
mod tests;

pub use capture::Capture;
pub(super) use carry::waiting;
pub use carry::CarryOver;
pub use git::{Commit, GitError};
pub use release::Release;

/// Most `git log` processes at once.
const MAX_GIT: usize = 2;

/// The local day, read each time it is needed: no timer watches for midnight.
#[cfg(not(test))]
pub fn system_day() -> Day {
    let (year, month, day) = super::today();
    Day::new(year, month as u8, day as u8).unwrap_or_else(|| unreachable!("a real date"))
}

/// Tests never see the real date.
#[cfg(test)]
pub fn system_day() -> Day {
    tests::clock()
}

/// The local `HH:MM` of now.
#[cfg(not(test))]
fn system_time() -> String {
    eco_journal::local(&quetzal_mcp::now()).map_or_else(|| "00:00".into(), |(_, time)| time)
}

#[cfg(test)]
fn system_time() -> String {
    "14:32".into()
}

/// "jueves 24 dic 2026".
pub fn day_label(day: Day) -> String {
    const WEEKDAYS: [&str; 7] = [
        "domingo",
        "lunes",
        "martes",
        "miércoles",
        "jueves",
        "viernes",
        "sábado",
    ];
    let weekday = Date::new(day.year().into(), day.month(), day.day())
        .map_or("", |d| WEEKDAYS[usize::from(d.weekday() % 7)]);
    let month = month_name_short(day.month(), "es").unwrap_or_default();
    format!(
        "{weekday} {} {} {}",
        day.day(),
        month.to_lowercase(),
        day.year()
    )
}

/// Where daily notes are: the diary folder, and the folder new notes go to, where they were
/// made before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diary {
    pub journal: Places,
    pub before: Places,
}

impl Diary {
    pub fn of(settings: &Settings) -> Self {
        let places = |folder: &str| Places {
            folder: folder.to_string(),
            format: settings.daily_format.clone(),
        };
        Self {
            journal: places(&settings.journal_folder),
            before: places(&settings.new_note_folder),
        }
    }

    /// The day whose note a path of the vault is.
    pub fn day_of(&self, rel: &str) -> Option<Day> {
        self.journal.day_of(rel).or_else(|| self.before.day_of(rel))
    }

    /// The note of `day`; one the user already has among the new notes wins.
    pub fn note_of(&self, vault: &Vault, day: Day) -> Option<NoteId> {
        [&self.before, &self.journal]
            .into_iter()
            .filter_map(|places| places.note(day))
            .find_map(|file| {
                vault
                    .notes()
                    .find(|n| n.root == 0 && n.rel_path.eq_ignore_ascii_case(&file))
                    .map(|n| n.id.clone())
            })
    }

    pub fn days(&self, vault: &Vault) -> BTreeSet<Day> {
        let mut days = vault.days_with_note(&self.journal);
        days.extend(vault.days_with_note(&self.before));
        days
    }
}

/// A task or a note of the panel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayRow {
    pub id: NoteId,
    pub title: String,
    /// The project, or the time it was done.
    pub detail: String,
    /// When an overdue task was due.
    pub late: Option<String>,
}

/// A repository of a mounted project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    pub name: String,
    /// The working tree `git log` runs in.
    pub tree: PathBuf,
    /// The same for every worktree.
    pub key: PathBuf,
}

/// What the panel says about one day.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DayData {
    pub day: Option<Day>,
    pub is_today: bool,
    /// The day's note, if it has one.
    pub note: Option<NoteId>,
    pub overdue: Vec<DayRow>,
    pub due: Vec<DayRow>,
    pub active: Vec<DayRow>,
    pub done: Vec<DayRow>,
    pub agents: Vec<AgentSection>,
    pub notes: Vec<DayRow>,
    pub boards: Vec<(PathBuf, String)>,
    /// On today: the last day with a note, when it has unchecked boxes.
    pub carry: Option<(Day, NoteId)>,
    pub repos: Vec<Repo>,
}

fn row(note: &NoteRecord, detail: Option<String>) -> DayRow {
    DayRow {
        id: note.id.clone(),
        title: note.title().to_string(),
        detail: detail.or_else(|| note.project.clone()).unwrap_or_default(),
        late: None,
    }
}

/// Everything the index knows about `day`, and the projects to ask git about.
pub fn gather(vault: &Vault, day: Day, today: Day, diary: &Diary) -> (DayData, Vec<ProjectRef>) {
    let view = vault.day(day, today, &diary.journal);
    let rows = |notes: Vec<&NoteRecord>| notes.into_iter().map(|n| row(n, None)).collect();
    let agents_file = diary.journal.agents(day);
    let agents = vault
        .notes()
        .find(|n| n.root == 0 && n.rel_path.eq_ignore_ascii_case(&agents_file))
        .map(|n| parse_agents(n.body()))
        .unwrap_or_default();
    let data = DayData {
        day: Some(day),
        is_today: day == today,
        note: diary.note_of(vault, day),
        overdue: view
            .overdue
            .into_iter()
            .map(|n| DayRow {
                late: n.task().and_then(|t| t.due).map(|due| {
                    let today = eco_tasks::Date {
                        year: today.year(),
                        month: today.month(),
                        day: today.day(),
                    };
                    crate::tasks::model::date_label(due, today)
                }),
                ..row(n, None)
            })
            .collect(),
        due: rows(view.due),
        active: rows(view.active),
        done: view
            .done
            .into_iter()
            .map(|d| row(d.note, Some(d.time)))
            .collect(),
        agents,
        notes: view
            .notes
            .into_iter()
            // Daily notes from before the diary folder are the diary too.
            .filter(|n| n.root != 0 || diary.before.day_of(&n.rel_path).is_none())
            .map(|n| row(n, None))
            .collect(),
        boards: view
            .boards
            .into_iter()
            .map(|b| (b.path().to_path_buf(), b.title().to_string()))
            .collect(),
        carry: (day == today)
            .then(|| carry::waiting(vault, today, diary))
            .flatten(),
        repos: Vec::new(),
    };
    (data, vault.mounted_projects())
}

/// One per repository, in the main folder when it is mounted. Folders outside a repository are
/// left out. Reads the disk.
pub fn repositories(projects: Vec<ProjectRef>) -> Vec<Repo> {
    let mut out: Vec<Repo> = Vec::new();
    for project in projects {
        let Some((tree, key)) = git::repository(&project.path) else {
            continue;
        };
        let main = tree == key;
        let repo = Repo {
            name: project.name,
            tree,
            key,
        };
        match out.iter_mut().find(|r| r.key == repo.key) {
            Some(same) if main => *same = repo,
            Some(_) => {}
            None => out.push(repo),
        }
    }
    out
}

/// Where the calendar hangs from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarFrom {
    Sidebar,
    Note,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Calendar {
    pub from: CalendarFrom,
    /// The first day of the month on screen.
    pub month: Day,
}

/// What `git log` said about a repository and a day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Commits {
    pub result: Result<Vec<Commit>, GitError>,
    /// Read after the day had ended: there will be no more.
    complete: bool,
}

/// What a panel was computed for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Key {
    day: Day,
    today: Day,
    generation: u64,
    diary: Diary,
}

#[derive(Default)]
pub struct JournalUi {
    /// A day without a note, shown in place of one.
    pub blank: Option<Day>,
    pub calendar: Option<Calendar>,
    /// The days with a note, for the calendar's dots.
    pub marked: BTreeSet<Day>,
    marked_for: Option<(u64, Diary)>,
    marked_task: Option<Task<()>>,
    /// The last panel computed; it shows only while its day does.
    pub data: DayData,
    key: Option<Key>,
    task: Option<Task<()>>,
    /// The panel is on screen.
    visible: bool,
    generation: u64,
    pub commits: HashMap<(Day, PathBuf), Commits>,
    running: HashSet<(Day, PathBuf)>,
    /// `git log` processes started, to check that none runs for a hidden panel.
    #[cfg(test)]
    pub runs: usize,
    /// The most that ran at once.
    #[cfg(test)]
    pub peak: usize,
    /// "Abrir en Hoy" is still to be done.
    start_today: bool,
}

impl JournalUi {
    pub fn new(start_today: bool) -> Self {
        Self {
            start_today,
            ..Self::default()
        }
    }

    /// The vault changed: what was computed is computed again when it shows.
    pub fn stale(&mut self) {
        self.generation += 1;
    }
}

/// Makes the day's note from the "Diario" template, unless it is there already. Runs on the
/// writer thread.
fn create(vault: &mut Vault, dir: &Path, diary: &Diary, day: Day) -> Result<NoteId, String> {
    if let Some(id) = diary.note_of(vault, day) {
        return Ok(id);
    }
    let rel = diary
        .journal
        .note(day)
        .ok_or("el nombre de la nota diaria no sirve como archivo")?;
    let title = rel.rsplit('/').next().unwrap_or(&rel);
    let title = title.strip_suffix(".md").unwrap_or(title);
    let filled = templates::all(dir)
        .into_iter()
        .find(|t| t.name.eq_ignore_ascii_case("diario"))
        .map(|t| templates::fill(&t.source, &day.iso(), title, ""));
    let body = filled.as_ref().map_or("", |f| f.body.as_str());
    let id = vault
        .create_note(0, &rel, "", &[], body)
        .map_err(|e| e.to_string())?;
    if let Some(front) = filled.as_ref().and_then(|f| f.front.as_ref()) {
        vault
            .add_front_matter(&id, front)
            .map_err(|e| e.to_string())?;
    }
    Ok(id)
}

impl QuetzalApp {
    pub(crate) fn diary(&self) -> Diary {
        Diary::of(&self.settings)
    }

    /// The day of the note on screen, or the day shown without one.
    pub fn shown_day(&self) -> Option<Day> {
        if self.current_nav() != super::Nav::Notes || self.settings_view.is_some() {
            return None;
        }
        match self.tabs.active() {
            Some(tab) if tab.root == 0 => self.diary().day_of(&tab.rel_path),
            Some(_) => None,
            None => self.journal.blank,
        }
    }

    /// Where the note of `day` can be.
    fn day_files(&self, day: Day, diary: &Diary) -> Vec<PathBuf> {
        [&diary.before, &diary.journal]
            .into_iter()
            .filter_map(|places| places.note(day))
            .map(|rel| self.vault_dir.join(rel))
            .collect()
    }

    /// "Hoy" and Ctrl+Shift+D: today's note, made if missing.
    pub fn open_daily_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_journal_day(system_day(), window, cx);
    }

    /// Opens the note of `day`, creating it first if there is none.
    pub fn open_journal_day(&mut self, day: Day, window: &mut Window, cx: &mut Context<Self>) {
        self.journal.calendar = None;
        let Some(service) = self.service.clone() else {
            return;
        };
        let diary = self.diary();
        let found = diary.note_of(&service.read(), day);
        if let Some(id) = found {
            return self.open_note_tab(&id, window, cx);
        }
        let dir = self.vault_dir.clone();
        let done = service.submit(move |vault| create(vault, &dir, &diary, day));
        // A new note is for writing.
        if self.view == View::Preview {
            self.view = View::Edit;
        }
        self.open_when_done(done, window, cx);
    }

    /// Goes to `day` without writing anything: its note, or its panel and "Crear nota".
    pub fn show_journal_day(&mut self, day: Day, window: &mut Window, cx: &mut Context<Self>) {
        self.journal.calendar = None;
        let Some(service) = self.service.clone() else {
            return;
        };
        let found = self.diary().note_of(&service.read(), day);
        if let Some(id) = found {
            return self.open_note_tab(&id, window, cx);
        }
        if !self.close_tasks(window, cx) {
            return;
        }
        self.save_active(cx);
        self.close_completion(cx);
        self.selection.clear();
        self.settings_view = None;
        self.graph_open = false;
        self.graph.update(cx, |g, _| g.release());
        self.plans_open = false;
        self.leave_canvases(cx);
        self.tabs.set_aside();
        self.journal.blank = Some(day);
        self.focus_editor(window, cx);
        cx.notify();
    }

    /// Back from a day without a note to the tab it covered.
    pub fn leave_blank_day(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.journal.blank = None;
        self.tabs.bring_back();
        self.refresh_context(cx);
        self.focus_editor(window, cx);
        cx.notify();
    }

    /// "Abrir en Hoy al iniciar": once, after the saved tabs are back.
    pub(super) fn open_today_at_start(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.journal.start_today) {
            return;
        }
        let window = self.window_handle();
        cx.defer(move |cx| {
            // A failed update means the window is gone.
            let _ = window.update(cx, |app, window, cx| app.open_daily_note(window, cx));
        });
    }

    pub fn toggle_calendar(&mut self, from: CalendarFrom, cx: &mut Context<Self>) {
        let open = self.journal.calendar.is_some_and(|c| c.from == from);
        let day = self.shown_day().unwrap_or_else(system_day);
        self.journal.calendar = (!open)
            .then(|| Day::new(day.year(), day.month(), 1))
            .flatten()
            .map(|month| Calendar { from, month });
        cx.notify();
    }

    pub fn close_calendar_of_days(&mut self, cx: &mut Context<Self>) {
        self.journal.calendar = None;
        cx.notify();
    }

    pub fn turn_month(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(calendar) = &mut self.journal.calendar {
            // The day before the first is in the month before; 31 days on, in the next one.
            let other = if forward {
                (0..31).fold(calendar.month, |day, _| day.next())
            } else {
                calendar.month.prev()
            };
            if let Some(month) = Day::new(other.year(), other.month(), 1) {
                calendar.month = month;
            }
            cx.notify();
        }
    }

    /// Called while drawing: starts whatever the calendar and the panel on screen still lack.
    /// `panel` says whether the day panel has a place to show.
    pub(crate) fn sync_journal(&mut self, panel: bool, cx: &mut Context<Self>) {
        self.sync_marks(cx);
        let day = self.shown_day().filter(|_| panel);
        let (Some(day), Some(service)) = (day, &self.service) else {
            self.journal.visible = false;
            return;
        };
        let shared = service.shared();
        let was = self.journal.key.as_ref().map(|k| k.day);
        let opened = !self.journal.visible || was != Some(day);
        self.journal.visible = true;
        if opened {
            // What may have grown since, or failed, is read again.
            self.journal
                .commits
                .retain(|(of, _), c| *of != day || (c.complete && c.result.is_ok()));
        }
        let key = Key {
            day,
            today: system_day(),
            generation: self.journal.generation,
            diary: self.diary(),
        };
        // Coming back to the panel computes it again: other views write without telling it.
        if !opened && self.journal.key.as_ref() == Some(&key) {
            return;
        }
        self.journal.key = Some(key.clone());
        let asked = key.clone();
        let work = cx.background_spawn(async move {
            let (mut data, projects) = {
                let vault = service::read(&shared);
                gather(&vault, asked.day, asked.today, &asked.diary)
            };
            // Off the index's lock: this looks at the disk.
            data.repos = repositories(projects);
            data
        });
        self.journal.task = Some(cx.spawn(async move |this, cx| {
            let data = work.await;
            // A failed update means the window is gone.
            let _ = this.update(cx, |app, cx| app.show_day_data(&key, data, cx));
        }));
    }

    /// Takes a computed panel, unless another day or a newer vault was asked for meanwhile.
    fn show_day_data(&mut self, key: &Key, data: DayData, cx: &mut Context<Self>) {
        if self.journal.key.as_ref() != Some(key) {
            return;
        }
        self.journal.data = data;
        self.read_commits(cx);
        cx.notify();
    }

    /// Starts `git log` for the repositories of the day on screen that have no answer yet,
    /// [`MAX_GIT`] at most at once. Each one that ends starts the next.
    fn read_commits(&mut self, cx: &mut Context<Self>) {
        let journal = &mut self.journal;
        let (true, Some(day)) = (journal.visible, journal.data.day) else {
            return;
        };
        if journal.key.as_ref().is_none_or(|k| k.day != day) {
            return;
        }
        let complete = day < system_day();
        for repo in &journal.data.repos {
            if journal.running.len() >= MAX_GIT {
                break;
            }
            let id = (day, repo.key.clone());
            if journal.commits.contains_key(&id) || !journal.running.insert(id.clone()) {
                continue;
            }
            #[cfg(test)]
            {
                journal.runs += 1;
                journal.peak = journal.peak.max(journal.running.len());
            }
            let tree = repo.tree.clone();
            let work = cx.background_spawn(async move { git::log(&tree, day) });
            cx.spawn(async move |this, cx| {
                let result = work.await;
                let _ = this.update(cx, |app, cx| {
                    app.journal.running.remove(&id);
                    app.journal.commits.insert(id, Commits { result, complete });
                    app.read_commits(cx);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// The dots of the open calendar.
    fn sync_marks(&mut self, cx: &mut Context<Self>) {
        let (Some(_), Some(service)) = (self.journal.calendar, &self.service) else {
            return;
        };
        let wanted = (self.journal.generation, self.diary());
        if self.journal.marked_for.as_ref() == Some(&wanted) {
            return;
        }
        let (shared, diary) = (service.shared(), wanted.1.clone());
        self.journal.marked_for = Some(wanted);
        let work = cx.background_spawn(async move { diary.days(&service::read(&shared)) });
        self.journal.marked_task = Some(cx.spawn(async move |this, cx| {
            let marked = work.await;
            let _ = this.update(cx, |app, cx| {
                app.journal.marked = marked;
                cx.notify();
            });
        }));
    }
}
