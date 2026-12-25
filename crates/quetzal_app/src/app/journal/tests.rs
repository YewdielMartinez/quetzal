//! The diary on temporary folders and a fixed clock.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use eco_journal::{Day, Span};
use gpui::{Modifiers, TestAppContext};
use quetzal_vault::{Root, RootKind, Vault};

use super::git::tests::{commit, git, midnight};
use super::*;
use crate::app::Section;
use crate::settings::Settings;
use crate::tasks::load::tests::{task_text, write};
use crate::tasks::window_tests::{open, open_with, until, Rig};

mod actions;

thread_local!(static CLOCK: Cell<Option<Day>> = const { Cell::new(None) });

fn day(iso: &str) -> Day {
    Day::parse_iso(iso).unwrap()
}

/// What the app takes for today: 2026-03-10 unless a test says otherwise.
pub(super) fn clock() -> Day {
    CLOCK.get().unwrap_or_else(|| day("2026-03-10"))
}

const TODAY: &str = "Diario/2026-03-10.md";

/// Every file and folder under `dir`.
fn listing(dir: &Path) -> BTreeSet<PathBuf> {
    let mut out = BTreeSet::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(listing(&path));
        }
        out.insert(path);
    }
    out
}

impl Rig<'_> {
    fn show_day(&mut self, iso: &str) {
        let day = day(iso);
        self.app.update_in(self.cx, |app, window, cx| {
            app.show_journal_day(day, window, cx);
        });
    }

    /// Waits for the panel of the day on screen.
    fn panel(&mut self) -> DayData {
        until(&self.app, self.cx, |app| {
            app.shown_day().is_some()
                && app.journal.data.day == app.shown_day()
                && app.journal.running.is_empty()
        });
        self.app
            .read_with(self.cx, |app, _| app.journal.data.clone())
    }

    fn today_note(&mut self) {
        self.app.update_in(self.cx, |app, window, cx| {
            app.open_daily_note(window, cx);
        });
        until(&self.app, self.cx, |app| app.tabs.active().is_some());
    }

    fn tap_on(&mut self, selector: &'static str) {
        self.cx.run_until_parked();
        let bounds = self
            .cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("{selector} is not on screen"));
        self.cx.simulate_click(bounds.center(), Modifiers::none());
        self.cx.run_until_parked();
    }

    fn redraw(&mut self) {
        self.app.update(self.cx, |_, cx| cx.notify());
        self.cx.run_until_parked();
    }
}

fn titles(rows: &[DayRow]) -> Vec<&str> {
    rows.iter().map(|r| r.title.as_str()).collect()
}

#[test]
fn days_read_as_a_person_would_say_them() {
    assert_eq!(day_label(day("2026-12-24")), "jueves 24 dic 2026");
    assert_eq!(day_label(day("2026-03-01")), "domingo 1 mar 2026");
}

#[test]
fn the_older_daily_note_wins_and_counts() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path().join("Notas/2026-03-09.md"), "vieja");
    write(dir.path().join("Diario/2026-03-09.md"), "nueva");
    write(dir.path().join("Diario/2026-03-08.md"), "otra");
    let settings = Settings {
        new_note_folder: "Notas".into(),
        ..Settings::default()
    };
    let diary = Diary::of(&settings);
    let vault = Vault::open(vec![Root::new(dir.path(), RootKind::Vault)]).unwrap();
    let id = diary.note_of(&vault, day("2026-03-09")).unwrap();
    assert_eq!(vault.get(&id).unwrap().rel_path, "Notas/2026-03-09.md");
    assert_eq!(diary.day_of("Notas/2026-03-09.md"), Some(day("2026-03-09")));
    assert_eq!(
        diary.days(&vault),
        BTreeSet::from([day("2026-03-08"), day("2026-03-09")])
    );
}

#[test]
fn the_panel_gathers_the_day() {
    let dir = tempfile::tempdir().unwrap();
    let at = |rel: &str, text: &str| write(dir.path().join(rel), text);
    at(
        "Tareas/Vieja.md",
        &task_text(1, "todo", "due: 2026-03-01\n"),
    );
    at("Tareas/Hoy.md", &task_text(2, "todo", "due: 2026-03-10\n"));
    at("Tareas/Curso.md", &task_text(3, "in-progress", ""));
    at(
        "Diario/Agentes/2026-03-10 (agentes).md",
        "## quetzal\n\n- 09:00 · claude-1 · agregado · El panel\n",
    );
    at("Idea.md", "x");
    at("2026-03-01.md", "an old daily note");
    let vault = Vault::open(vec![Root::new(dir.path(), RootKind::Vault)]).unwrap();
    let diary = Diary::of(&Settings::default());
    // The files were written now, whatever day that is.
    let written = {
        let note = vault.notes().find(|n| n.title() == "Idea").unwrap();
        let mut found = day("2020-01-01");
        while !Span::over(found, found).has_time(note.mtime) {
            found = found.next();
        }
        found
    };
    let (data, _) = gather(&vault, day("2026-03-10"), day("2026-03-10"), &diary);
    assert!(data.is_today);
    assert_eq!(titles(&data.overdue), ["Vieja"]);
    assert_eq!(titles(&data.due), ["Hoy"]);
    assert_eq!(titles(&data.active), ["Curso"]);
    assert_eq!(data.agents[0].project, "quetzal");
    assert_eq!(data.agents[0].lines[0].text, "El panel");
    let (other, _) = gather(&vault, day("2026-03-01"), day("2026-03-10"), &diary);
    assert_eq!(titles(&other.due), ["Vieja"]);
    assert!(other.overdue.is_empty() && other.active.is_empty() && other.agents.is_empty());
    let (then, _) = gather(&vault, written, day("2026-03-10"), &diary);
    assert_eq!(titles(&then.notes), ["Idea"]);
}

#[gpui::test]
fn looking_at_days_writes_nothing(cx: &mut TestAppContext) {
    let due = task_text(1, "todo", "due: 2026-03-08\n");
    let mut rig = open(cx, &[("Tareas/Uno.md", due)]);
    let before = listing(&rig.vault);
    rig.show_day("2026-03-08");
    let data = rig.panel();
    assert_eq!(titles(&data.due), ["Uno"]);
    assert_eq!(data.note, None);
    rig.tap_on("journal-prev");
    rig.tap_on("journal-next");
    rig.tap_on("journal-next");
    assert_eq!(rig.panel().day, Some(day("2026-03-09")));
    rig.tap_on("journal-date");
    rig.tap_on("cal-2026-03-20");
    assert_eq!(rig.panel().day, Some(day("2026-03-20")));
    rig.app.read_with(rig.cx, |app, _| {
        assert!(app.journal.calendar.is_none());
        assert_eq!(app.journal.blank, Some(day("2026-03-20")));
        assert!(app.tabs.active().is_none());
    });
    assert!(rig.cx.debug_bounds("journal-create").is_some());
    assert_eq!(listing(&rig.vault), before);
}

#[gpui::test]
fn hoy_and_crear_nota_use_the_template_once(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[]);
    rig.tap_on("journal-today");
    until(&rig.app, rig.cx, |app| app.tabs.active().is_some());
    let text = rig.read(TODAY);
    assert!(
        text.contains("tags: [diario]") && text.contains("# 2026-03-10"),
        "{text}"
    );
    assert!(!text.contains("project:"), "{text}");
    // Twice before the first is done: one note, no error.
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.open_journal_day(day("2026-03-12"), window, cx);
        app.open_journal_day(day("2026-03-12"), window, cx);
    });
    until(&rig.app, rig.cx, |app| app.tabs.items().len() == 2);
    rig.app.read_with(rig.cx, |app, _| {
        // The only notice may be about the test's missing data folder.
        let notice = app.notice.as_deref().unwrap_or_default();
        assert!(!notice.contains("crear"), "{notice}");
    });
    rig.today_note();
    assert_eq!(
        rig.app.read_with(rig.cx, |app, _| app.tabs.items().len()),
        2
    );

    rig.show_day("2026-03-11");
    rig.tap_on("journal-create");
    until(&rig.app, rig.cx, |app| app.tabs.items().len() == 3);
    assert!(rig.read("Diario/2026-03-11.md").contains("# 2026-03-11"));
    rig.app.read_with(rig.cx, |app, _| {
        assert_eq!(app.journal.blank, None);
        assert_eq!(app.shown_day(), Some(day("2026-03-11")));
    });
}

#[gpui::test]
fn the_older_daily_note_opens_instead_of_a_second_one(cx: &mut TestAppContext) {
    let files = [("Notas/2026-03-10.md", "vieja".to_string())];
    let mut rig = open_with(cx, &files, |_| Settings {
        new_note_folder: "Notas".into(),
        ..Settings::default()
    });
    let before = listing(&rig.vault);
    rig.today_note();
    rig.app.read_with(rig.cx, |app, _| {
        assert_eq!(app.tabs.active().unwrap().rel_path, "Notas/2026-03-10.md");
        assert_eq!(app.shown_day(), Some(clock()));
    });
    rig.tap_on("journal-prev");
    rig.tap_on("journal-next");
    rig.app.read_with(rig.cx, |app, _| {
        assert_eq!(app.tabs.active().unwrap().rel_path, "Notas/2026-03-10.md");
    });
    rig.tap_on("journal-date");
    until(&rig.app, rig.cx, |app| {
        app.journal.marked.contains(&clock())
    });
    assert_eq!(listing(&rig.vault), before);
}

#[gpui::test]
fn a_late_panel_of_another_day_is_dropped(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[]);
    rig.show_day("2026-03-08");
    rig.panel();
    let old = rig
        .app
        .read_with(rig.cx, |app, _| app.journal.key.clone().unwrap());
    rig.show_day("2026-03-09");
    rig.panel();
    rig.app.update(rig.cx, |app, cx| {
        let late = DayData {
            day: Some(old.day),
            ..DayData::default()
        };
        app.show_day_data(&old, late, cx);
        assert_eq!(app.journal.data.day, Some(day("2026-03-09")));
    });
}

#[gpui::test]
fn a_day_without_a_note_hides_the_tab_behind_it(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[]);
    rig.today_note();
    rig.show_day("2026-03-01");
    rig.app.read_with(rig.cx, |app, _| {
        assert!(
            app.tabs.active().is_none(),
            "nothing types into a hidden note"
        );
        assert!(app.shown_note().is_none());
    });
    rig.cx.simulate_keystrokes("ctrl-w");
    rig.app.read_with(rig.cx, |app, _| {
        assert_eq!(app.journal.blank, None);
        assert_eq!(app.tabs.items().len(), 1);
        assert_eq!(app.shown_day(), Some(clock()));
    });
}

#[gpui::test]
fn midnight_is_noticed_without_a_timer(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[]);
    rig.today_note();
    assert!(rig.panel().is_today);
    CLOCK.set(Some(day("2026-03-11")));
    rig.redraw();
    until(&rig.app, rig.cx, |app| !app.journal.data.is_today);
    rig.today_note();
    until(&rig.app, rig.cx, |app| app.tabs.items().len() == 2);
}

#[gpui::test]
fn abrir_en_hoy_adds_todays_tab_to_the_saved_ones(cx: &mut TestAppContext) {
    let files = [("Alfa.md", "a".to_string())];
    let rig = open_with(cx, &files, |vault| Settings {
        open_today: true,
        open_tabs: vec![vault.join("Alfa.md")],
        active_tab: Some(vault.join("Alfa.md")),
        ..Settings::default()
    });
    until(&rig.app, rig.cx, |app| {
        app.tabs.active().is_some_and(|t| t.rel_path == TODAY)
    });
    rig.app
        .read_with(rig.cx, |app, _| assert_eq!(app.tabs.items().len(), 2));
}

#[gpui::test]
fn abrir_en_hoy_is_off_by_default(cx: &mut TestAppContext) {
    let rig = open(cx, &[]);
    rig.cx.run_until_parked();
    assert!(!rig.vault.join("Diario").exists());
}

#[gpui::test]
fn abrir_en_hoy_with_a_vault_that_cannot_be_read_still_starts(cx: &mut TestAppContext) {
    let rig = open_with(cx, &[], |vault| {
        // A file where the vault should be.
        std::fs::remove_dir(vault).unwrap();
        std::fs::write(vault, "no soy una carpeta").unwrap();
        Settings {
            open_today: true,
            ..Settings::default()
        }
    });
    rig.cx.run_until_parked();
    rig.app
        .read_with(rig.cx, |app, _| assert!(app.tabs.items().is_empty()));
    assert!(rig.vault.is_file());
}

/// Mounts projects with a repository each, with a commit today and one two days ago.
fn mount_projects(rig: &mut Rig, names: &[&str]) {
    let mut roots = Vec::new();
    for name in names {
        let project = rig.dir.path().join(name);
        let notes = project.join(".selachi/notes");
        std::fs::create_dir_all(&notes).unwrap();
        git(&project, &["init", "-q"], None);
        commit(&project, "antiguo", midnight(clock().prev().prev()) + 3600);
        commit(
            &project,
            &format!("cambio en {name}"),
            midnight(clock()) + 3600,
        );
        let kind = RootKind::SelachiProject {
            name: (*name).to_string(),
        };
        roots.push(Root::new(notes, kind));
    }
    let service = rig
        .app
        .read_with(rig.cx, |app, _| app.service.clone().unwrap());
    let (_, changes) = futures::executor::block_on(service.mount(roots)).unwrap();
    rig.app
        .update(rig.cx, |app, cx| app.on_changes(&changes, cx));
}

fn subjects(app: &QuetzalApp) -> Vec<String> {
    let mut out: Vec<String> = app
        .journal
        .commits
        .iter()
        .filter(|((of, _), _)| Some(*of) == app.shown_day())
        .flat_map(|(_, c)| c.result.clone().unwrap())
        .map(|c| c.subject)
        .collect();
    out.sort();
    out
}

#[gpui::test]
fn git_runs_only_for_a_panel_on_screen(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[]);
    rig.app.update(rig.cx, |app, cx| {
        app.inspector_open = false;
        cx.notify();
    });
    rig.today_note();
    mount_projects(&mut rig, &["uno", "dos", "tres"]);
    rig.cx.run_until_parked();
    rig.app
        .read_with(rig.cx, |app, _| assert_eq!(app.journal.runs, 0));

    rig.app.update(rig.cx, |app, cx| {
        app.inspector_open = true;
        cx.notify();
    });
    until(&rig.app, rig.cx, |app| app.journal.commits.len() == 3);
    rig.app.read_with(rig.cx, |app, _| {
        assert_eq!(app.journal.runs, 3);
        assert_eq!(app.journal.peak, MAX_GIT);
        assert_eq!(
            subjects(app),
            ["cambio en dos", "cambio en tres", "cambio en uno"]
        );
    });

    // A change of the vault reads the panel again, not git.
    rig.app.update(rig.cx, |app, cx| app.after_write(cx));
    rig.panel();
    assert_eq!(rig.app.read_with(rig.cx, |app, _| app.journal.runs), 3);

    // A past day is read once; today, again each time its panel opens.
    rig.show_day("2026-03-08");
    until(&rig.app, rig.cx, |app| {
        app.journal.runs == 6 && app.journal.running.is_empty()
    });
    rig.app
        .read_with(rig.cx, |app, _| assert_eq!(subjects(app), ["antiguo"; 3]));
    rig.today_note();
    until(&rig.app, rig.cx, |app| {
        app.journal.runs == 9 && app.journal.running.is_empty()
    });
    rig.show_day("2026-03-08");
    rig.panel();
    assert_eq!(rig.app.read_with(rig.cx, |app, _| app.journal.runs), 9);
}

#[gpui::test]
fn the_vault_page_sets_the_diary_folder(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[]);
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.open_settings(Section::Vault, window, cx);
    });
    let type_folder = |rig: &mut Rig, text: &str| {
        rig.app.update(rig.cx, |app, cx| {
            let field = app.settings_view.as_ref().unwrap().journal.clone();
            field.update(cx, |f, cx| {
                f.select_all(cx);
                f.insert(text, cx);
            });
        });
        rig.cx.run_until_parked();
        rig.app.read_with(rig.cx, |app, _| {
            let invalid = app.settings_view.as_ref().unwrap().journal_invalid;
            (app.settings.journal_folder.clone(), invalid)
        })
    };
    assert_eq!(
        type_folder(&mut rig, "Bitácora"),
        ("Bitácora".into(), false)
    );
    assert_eq!(type_folder(&mut rig, "../fuera"), ("Bitácora".into(), true));
}
