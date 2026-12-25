//! "Pasar lo pendiente a hoy", quick capture and "Resumen de versión".

use std::os::windows::fs::OpenOptionsExt as _;

use super::*;
use crate::app::{Command, Dialog};

const BEFORE: &str = "Diario/2026-03-06.md";
const OLD: &str = "# viernes\n\n- [ ] llamar\n  - [ ] anotar\n- [x] hecho\n- [ ] comprar\n";

fn old() -> (&'static str, String) {
    (BEFORE, OLD.to_string())
}

/// Keeps a file from being replaced or written while it lives; it can still be read.
fn locked(path: &Path) -> std::fs::File {
    std::fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(path)
        .unwrap()
}

impl Rig<'_> {
    fn open_file(&mut self, rel: &str) {
        let path = self.vault.join(rel);
        self.app.update_in(self.cx, |app, window, cx| {
            let service = app.service.clone().unwrap();
            let found = service
                .read()
                .notes()
                .find(|n| n.path() == path)
                .map(|n| n.id.clone());
            app.open_note_tab(&found.unwrap(), window, cx);
        });
        self.cx.run_until_parked();
    }

    /// Types at the end of the open note, without saving.
    fn type_in_note(&mut self, text: &str) {
        self.app.update(self.cx, |app, cx| {
            let editor = app.tabs.active().unwrap().editor.clone();
            editor.update(cx, |field, cx| {
                let end = field.text().len();
                field.replace_range(end..end, text, cx);
            });
        });
        self.cx.run_until_parked();
    }

    fn editor_text(&mut self) -> String {
        self.app.read_with(self.cx, |app, cx| {
            app.tabs
                .active()
                .unwrap()
                .editor
                .read(cx)
                .text()
                .to_string()
        })
    }

    fn notice_text(&mut self) -> String {
        self.app
            .read_with(self.cx, |app, _| app.notice.clone().unwrap_or_default())
    }

    /// Today's panel, then the dialog.
    fn ask_carry(&mut self) {
        self.show_day("2026-03-10");
        until(&self.app, self.cx, |app| app.journal.data.carry.is_some());
        self.app.update(self.cx, |app, cx| app.ask_carry(cx));
        self.cx.run_until_parked();
    }

    fn accept(&mut self) {
        self.app.update_in(self.cx, |app, window, cx| {
            app.confirm_dialog(window, cx);
        });
        self.cx.run_until_parked();
    }

    fn capture(&mut self, text: &str) {
        self.cx.simulate_keystrokes("ctrl-shift-j");
        self.app.update(self.cx, |app, cx| {
            let field = app
                .capture
                .as_ref()
                .expect("no capture field")
                .field
                .clone();
            field.update(cx, |f, cx| f.set_text(text, cx));
        });
        self.cx.simulate_keystrokes("enter");
        self.cx.run_until_parked();
    }

    fn captured(&mut self) {
        until(&self.app, self.cx, |app| app.capture.is_none());
    }
}

const MOVED: &str =
    "# viernes\n\n- llamar → [[2026-03-10]]\n  - anotar → [[2026-03-10]]\n- [x] hecho\n- comprar → [[2026-03-10]]\n";

#[gpui::test]
fn the_button_shows_only_on_today_and_only_with_something_left(cx: &mut TestAppContext) {
    let files = [
        ("Diario/2026-03-02.md", "- [ ] olvidado".to_string()),
        old(),
    ];
    let mut rig = open(cx, &files);
    rig.show_day("2026-03-10");
    // Not yesterday: the last day that has a note.
    assert_eq!(rig.panel().carry.unwrap().0, day("2026-03-06"));
    rig.cx.run_until_parked();
    assert!(rig.cx.debug_bounds("day-carry").is_some());
    assert!(rig.cx.debug_bounds("day-release").is_some());
    rig.show_day("2026-03-06");
    assert_eq!(rig.panel().carry, None);
    rig.cx.run_until_parked();
    assert!(rig.cx.debug_bounds("day-carry").is_none());
    // A later day with a note and nothing left hides it.
    write(rig.vault.join("Diario/2026-03-09.md"), "- [x] todo hecho");
    let path = rig.vault.join("Diario/2026-03-09.md");
    rig.app.update(rig.cx, |app, cx| {
        app.index_written(vec![path], cx);
    });
    rig.show_day("2026-03-10");
    until(&rig.app, rig.cx, |app| {
        app.journal.data.day == Some(clock()) && app.journal.data.carry.is_none()
    });
}

#[gpui::test]
fn what_is_left_moves_to_today(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[old()]);
    rig.ask_carry();
    rig.app.read_with(rig.cx, |app, _| {
        let Some(Dialog::Carry(state)) = &app.dialog else {
            panic!("no dialog");
        };
        assert_eq!(state.chosen, [true, true, true]);
    });
    rig.tap_on("carry-line-2");
    rig.accept();
    let today = rig.read(TODAY);
    assert!(today.contains("# 2026-03-10"), "{today}");
    assert!(today.ends_with("- [ ] llamar\n  - [ ] anotar\n"), "{today}");
    assert_eq!(
        rig.read(BEFORE),
        "# viernes\n\n- llamar → [[2026-03-10]]\n  - anotar → [[2026-03-10]]\n- [x] hecho\n- [ ] comprar\n"
    );
    // The blank day became the note.
    rig.app.read_with(rig.cx, |app, _| {
        assert!(app.dialog.is_none());
        assert_eq!(app.tabs.active().unwrap().rel_path, TODAY);
    });
}

#[gpui::test]
fn unsaved_text_of_both_notes_is_written_first(cx: &mut TestAppContext) {
    let files = [old(), (TODAY, "hoy\n".to_string())];
    let mut rig = open(cx, &files);
    rig.open_file(BEFORE);
    rig.type_in_note("- [ ] nuevo\n");
    rig.open_file(TODAY);
    rig.type_in_note("sin guardar\n");
    rig.ask_carry();
    rig.accept();
    assert_eq!(
        rig.read(TODAY),
        "hoy\nsin guardar\n\n- [ ] llamar\n  - [ ] anotar\n- [ ] comprar\n- [ ] nuevo\n"
    );
    assert_eq!(
        rig.read(BEFORE),
        format!("{MOVED}- nuevo → [[2026-03-10]]\n")
    );
    // Both tabs show what is on disk, and nothing is left to save over it.
    rig.app.read_with(rig.cx, |app, cx| {
        for tab in app.tabs.items() {
            assert!(!tab.doc.dirty && !tab.doc.in_conflict());
            let shown = tab.editor.read(cx).text();
            assert!(shown.contains("llamar"), "{}: {shown}", tab.rel_path);
        }
    });
}

fn conflict_stops_it(cx: &mut TestAppContext, rel: &str) {
    let files = [old(), (TODAY, "hoy\n".to_string())];
    let mut rig = open(cx, &files);
    rig.open_file(BEFORE);
    rig.open_file(TODAY);
    rig.ask_carry();
    // Unsaved text while the dialog is open, and the file changes outside, not told yet.
    let path = rig.vault.join(rel);
    rig.app.update(rig.cx, |app, cx| {
        let tabs = app.tabs.items().iter();
        let editor = tabs
            .into_iter()
            .find(|t| t.path == path)
            .unwrap()
            .editor
            .clone();
        editor.update(cx, |field, cx| {
            let end = field.text().len();
            field.replace_range(end..end, "mío\n", cx);
        });
    });
    rig.cx.run_until_parked();
    let disk = format!("{}ajeno\n", rig.read(rel));
    write(rig.vault.join(rel), &disk);
    rig.accept();
    assert!(
        rig.notice_text().contains("Resuelve"),
        "{}",
        rig.notice_text()
    );
    assert_eq!(rig.read(rel), disk);
    rig.app.read_with(rig.cx, |app, cx| {
        let tab = app.tabs.items().iter().find(|t| t.path == path).unwrap();
        assert!(tab.editor.read(cx).text().ends_with("mío\n"));
    });
    if rel == BEFORE {
        assert_eq!(rig.read(TODAY), "hoy\n");
    } else {
        assert_eq!(rig.read(BEFORE), OLD);
    }
}

#[gpui::test]
fn todays_note_in_conflict_stops_it(cx: &mut TestAppContext) {
    conflict_stops_it(cx, TODAY);
}

#[gpui::test]
fn the_old_note_in_conflict_stops_it(cx: &mut TestAppContext) {
    conflict_stops_it(cx, BEFORE);
}

#[gpui::test]
fn what_changed_on_disk_meanwhile_is_kept(cx: &mut TestAppContext) {
    let files = [old(), (TODAY, "hoy\n".to_string())];
    let mut rig = open(cx, &files);
    rig.open_file(TODAY);
    rig.ask_carry();
    write(rig.vault.join(TODAY), "hoy\notro equipo\n");
    write(
        rig.vault.join(BEFORE),
        "- [ ] llamar\n- [ ] añadido fuera\n",
    );
    rig.accept();
    assert_eq!(rig.read(TODAY), "hoy\notro equipo\n\n- [ ] llamar\n");
    assert_eq!(
        rig.read(BEFORE),
        "- llamar → [[2026-03-10]]\n- [ ] añadido fuera\n"
    );
}

#[gpui::test]
fn a_second_write_that_fails_says_so_and_loses_nothing(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[old()]);
    rig.ask_carry();
    let lock = locked(&rig.vault.join(BEFORE));
    rig.accept();
    assert!(
        rig.notice_text().contains("Se copió a hoy"),
        "{}",
        rig.notice_text()
    );
    assert_eq!(rig.read(BEFORE), OLD);
    assert!(rig.read(TODAY).contains("- [ ] comprar"));
    drop(lock);
}

#[gpui::test]
fn a_first_write_that_fails_changes_nothing(cx: &mut TestAppContext) {
    let files = [old(), (TODAY, "hoy\n".to_string())];
    let mut rig = open(cx, &files);
    rig.ask_carry();
    let lock = locked(&rig.vault.join(TODAY));
    rig.accept();
    assert!(
        rig.notice_text().contains("No se pasó nada"),
        "{}",
        rig.notice_text()
    );
    assert_eq!(rig.read(BEFORE), OLD);
    assert_eq!(rig.read(TODAY), "hoy\n");
    drop(lock);
}

#[gpui::test]
fn the_link_follows_the_name_format(cx: &mut TestAppContext) {
    let files = [("Diario/06-03-2026.md", "- [ ] llamar".to_string())];
    let mut rig = open_with(cx, &files, |_| Settings {
        daily_format: "DD-MM-YYYY".into(),
        ..Settings::default()
    });
    rig.ask_carry();
    rig.accept();
    assert_eq!(
        rig.read("Diario/06-03-2026.md"),
        "- llamar → [[10-03-2026]]"
    );
    assert!(rig.read("Diario/10-03-2026.md").contains("- [ ] llamar"));
}

#[gpui::test]
fn capture_writes_todays_note_and_returns_the_focus(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[("Alfa.md", "a".to_string())]);
    rig.open_file("Alfa.md");
    rig.capture("comprar pan");
    rig.captured();
    let text = rig.read(TODAY);
    assert!(text.contains("# 2026-03-10"), "{text}");
    assert!(text.ends_with("- 14:32 comprar pan\n"), "{text}");
    rig.cx.simulate_input("b");
    assert_eq!(rig.editor_text(), "ba");
    // A second one, to a note that is not open.
    rig.capture("leche");
    rig.captured();
    assert!(rig
        .read(TODAY)
        .ends_with("- 14:32 comprar pan\n- 14:32 leche\n"));
}

#[gpui::test]
fn capture_in_the_open_note_is_one_undo_step(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[(TODAY, "uno\ndos\n".to_string())]);
    rig.open_file(TODAY);
    rig.type_in_note("tres\n");
    rig.app.update(rig.cx, |app, cx| {
        let editor = app.tabs.active().unwrap().editor.clone();
        editor.update(cx, |f, cx| f.set_selection(1..2, cx));
    });
    rig.capture("idea");
    rig.captured();
    assert_eq!(rig.read(TODAY), "uno\ndos\ntres\n\n- 14:32 idea\n");
    rig.app.read_with(rig.cx, |app, cx| {
        let editor = app.tabs.active().unwrap().editor.read(cx);
        assert_eq!(editor.selection(), 1..2);
    });
    rig.cx.simulate_keystrokes("ctrl-z");
    assert_eq!(rig.editor_text(), "uno\ndos\ntres\n");
}

#[gpui::test]
fn capture_that_fails_keeps_the_field(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[(TODAY, "uno\n".to_string())]);
    let lock = locked(&rig.vault.join(TODAY));
    // Note closed.
    rig.capture("idea");
    until(&rig.app, rig.cx, |app| {
        app.capture.as_ref().is_some_and(|c| c.error.is_some())
    });
    rig.app.read_with(rig.cx, |app, cx| {
        assert_eq!(app.capture.as_ref().unwrap().field.read(cx).text(), "idea");
    });
    rig.cx.simulate_keystrokes("escape");
    // Note open: the editor does not keep a second copy.
    rig.open_file(TODAY);
    rig.capture("idea");
    rig.app.read_with(rig.cx, |app, _| {
        assert!(app.capture.as_ref().is_some_and(|c| c.error.is_some()));
    });
    assert_eq!(rig.editor_text(), "uno\n");
    drop(lock);
    rig.cx.simulate_keystrokes("enter");
    rig.captured();
    assert_eq!(rig.read(TODAY), "uno\n\n- 14:32 idea\n");
}

#[gpui::test]
fn capture_keeps_a_change_made_outside(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[(TODAY, "uno\n".to_string())]);
    rig.open_file(TODAY);
    write(rig.vault.join(TODAY), "uno\nfuera\n");
    rig.capture("idea");
    rig.captured();
    assert_eq!(rig.read(TODAY), "uno\nfuera\n\n- 14:32 idea\n");
}

#[gpui::test]
fn capture_as_a_task(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[]);
    rig.cx.simulate_keystrokes("ctrl-shift-j");
    rig.tap_on("capture-task");
    rig.cx.simulate_input("Renovar dominio");
    rig.cx.simulate_keystrokes("enter");
    rig.captured();
    assert!(rig
        .read("Tareas/Renovar dominio.md")
        .contains("status: todo"));
    assert!(!rig.vault.join("Diario").exists());
}

#[gpui::test]
fn a_task_that_cannot_be_written_keeps_the_field(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[("Tareas", "no soy una carpeta".to_string())]);
    rig.cx.simulate_keystrokes("ctrl-shift-j");
    rig.tap_on("capture-task");
    rig.cx.simulate_input("Renovar dominio");
    rig.cx.simulate_keystrokes("enter");
    until(&rig.app, rig.cx, |app| {
        app.capture.as_ref().is_some_and(|c| c.error.is_some())
    });
    rig.app.read_with(rig.cx, |app, cx| {
        let open = app.capture.as_ref().unwrap();
        assert_eq!(open.field.read(cx).text(), "Renovar dominio");
        assert!(!open.busy);
    });
}

#[gpui::test]
fn capture_works_from_every_view_but_not_over_a_dialog(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[]);
    let opens = |rig: &mut Rig| {
        rig.cx.simulate_keystrokes("ctrl-shift-j");
        let open = rig.app.read_with(rig.cx, |app, _| app.capture.is_some());
        rig.cx.simulate_keystrokes("escape");
        assert!(rig.app.read_with(rig.cx, |app, _| app.capture.is_none()));
        open
    };
    assert!(opens(&mut rig));
    // Nothing opens behind the field.
    rig.cx
        .simulate_keystrokes("ctrl-shift-j ctrl-n ctrl-p ctrl-shift-d");
    rig.app.read_with(rig.cx, |app, _| {
        assert!(app.capture.is_some() && app.dialog.is_none() && app.palette.is_none());
        assert!(app.tabs.items().is_empty());
    });
    rig.cx.simulate_keystrokes("escape");
    rig.cx.simulate_keystrokes("ctrl-g");
    assert!(opens(&mut rig), "graph");
    rig.cx.simulate_keystrokes("ctrl-shift-t");
    assert!(opens(&mut rig), "tasks");
    rig.cx.simulate_keystrokes("ctrl-,");
    assert!(opens(&mut rig), "settings");
    rig.cx.simulate_keystrokes("escape");
    rig.cx.simulate_keystrokes("ctrl-n");
    assert!(!opens(&mut rig), "dialog");
    // The dialog took the Esc, as always.
    assert!(rig.app.read_with(rig.cx, |app, _| app.dialog.is_none()));
    rig.cx.simulate_keystrokes("ctrl-p");
    assert!(!opens(&mut rig), "palette");
}

#[gpui::test]
fn capture_on_a_board_ends_the_text_and_uses_no_tool(cx: &mut TestAppContext) {
    let board = r#"{"type":"excalidraw","version":2,"elements":[],"appState":{},"files":{}}"#;
    let rig = open(cx, &[("Plano.excalidraw", board.to_string())]);
    let path = rig.vault.join("Plano.excalidraw");
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.open_canvas(path, window, cx);
    });
    until(&rig.app, rig.cx, |app| app.board_shown());
    rig.cx.run_until_parked();
    rig.cx.simulate_keystrokes("ctrl-shift-j");
    // Tool letters go to the field.
    rig.cx.simulate_input("r de idea");
    rig.app.read_with(rig.cx, |app, cx| {
        assert_eq!(
            app.capture.as_ref().unwrap().field.read(cx).text(),
            "r de idea"
        );
    });
    rig.cx.simulate_keystrokes("escape");
    rig.app.update_in(rig.cx, |app, window, cx| {
        use gpui::Focusable as _;
        assert!(app.canvas.view.focus_handle(cx).is_focused(window));
    });
}

#[gpui::test]
fn the_palette_has_both(cx: &mut TestAppContext) {
    let rig = open(cx, &[]);
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.run_command(Command::Capture, window, cx);
        assert!(app.capture.is_some());
        app.close_capture(window, cx);
        app.run_command(Command::Release, window, cx);
    });
    until(&rig.app, rig.cx, |app| {
        matches!(app.dialog, Some(Dialog::Release(_)))
    });
}

fn release_files() -> Vec<(&'static str, String)> {
    let done = task_text(1, "done", "");
    let done =
        format!("{done}\n## Bitácora\n\n- 2026-03-05 12:00 · usuario · Cambió el estado a done\n");
    vec![
        (
            "Diario/Agentes/2026-03-05 (agentes).md",
            "## Personal\n\n- 09:00 · claude-1 · agregado · El panel\n- 09:05 · claude-1 · interno · Orden\n\n## otro\n\n- 10:00 · claude-1 · agregado · Ajeno\n".to_string(),
        ),
        (
            "Diario/Agentes/2026-01-01 (agentes).md",
            "## personal\n\n- 09:00 · claude-1 · agregado · Muy viejo\n".to_string(),
        ),
        ("Tareas/Terminada.md", done),
    ]
}

impl Rig<'_> {
    fn ask_release(&mut self) {
        self.app.update_in(self.cx, |app, window, cx| {
            app.ask_release(window, cx);
        });
        until(&self.app, self.cx, |app| {
            matches!(app.dialog, Some(Dialog::Release(_)))
        });
        self.cx.run_until_parked();
    }

    /// `(from, to, file)` as the dialog has them.
    fn release_fields(&mut self) -> (String, String, Option<String>) {
        self.app.read_with(self.cx, |app, cx| {
            let Some(Dialog::Release(state)) = &app.dialog else {
                panic!("no dialog");
            };
            (
                state.from.read(cx).text().to_string(),
                state.to.read(cx).text().to_string(),
                state.file(cx),
            )
        })
    }

    fn make(&mut self, version: &str) {
        self.app.update(self.cx, |app, cx| {
            let Some(Dialog::Release(state)) = &app.dialog else {
                panic!("no dialog");
            };
            let field = state.version.clone();
            field.update(cx, |f, cx| f.set_text(version, cx));
        });
        self.accept();
        until(
            &self.app,
            self.cx,
            |app| !matches!(&app.dialog, Some(Dialog::Release(state)) if state.busy),
        );
    }

    fn release_error(&mut self) -> String {
        self.app.read_with(self.cx, |app, cx| {
            let Some(Dialog::Release(state)) = &app.dialog else {
                panic!("no dialog");
            };
            state
                .error
                .clone()
                .or_else(|| state.problem(cx))
                .unwrap_or_default()
        })
    }
}

#[gpui::test]
fn a_summary_is_made_once_and_the_next_one_starts_after_it(cx: &mut TestAppContext) {
    let mut rig = open(cx, &release_files());
    rig.ask_release();
    // 30 days back from the test's today.
    let (from, to, file) = rig.release_fields();
    assert_eq!(
        (from.as_str(), to.as_str(), file),
        ("2026-02-08", "2026-03-10", None)
    );
    rig.make("1/2");
    let note = rig.read("Versiones/Personal 12.md");
    assert_eq!(
        note,
        "---\nproject: Personal\nversion: 1/2\nfrom: 2026-02-08\nto: 2026-03-10\n---\n\
         # Personal 1/2\n\n## Agregado\n\n- El panel\n\n## Tareas terminadas\n\n- [[Terminada]]\n"
    );
    until(&rig.app, rig.cx, |app| {
        app.tabs
            .active()
            .is_some_and(|t| t.rel_path == "Versiones/Personal 12.md")
    });

    rig.ask_release();
    assert_eq!(rig.release_fields().0, "2026-03-11");
    rig.app.update(rig.cx, |app, cx| {
        let Some(Dialog::Release(state)) = &app.dialog else {
            panic!("no dialog");
        };
        let from = state.from.clone();
        from.update(cx, |f, cx| f.set_text("2026-03-01", cx));
    });
    rig.make("1/2");
    assert!(rig.release_error().contains("Ya hay una nota"));
    assert_eq!(rig.read("Versiones/Personal 12.md"), note);
}

#[gpui::test]
fn a_summary_that_appeared_meanwhile_is_not_replaced(cx: &mut TestAppContext) {
    let mut rig = open(cx, &release_files());
    rig.ask_release();
    write(rig.vault.join("Versiones/Personal 2.md"), "mía");
    rig.make("2");
    assert!(rig.release_error().contains("Ya hay una nota"));
    assert_eq!(rig.read("Versiones/Personal 2.md"), "mía");
}

#[gpui::test]
fn a_period_with_nothing_makes_no_note(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[]);
    rig.ask_release();
    rig.make("1.0");
    assert!(rig.release_error().contains("No hay nada"));
    assert!(!rig.vault.join("Versiones").exists());
    rig.cx.simulate_keystrokes("escape");
    assert!(rig.app.read_with(rig.cx, |app, _| app.dialog.is_none()));
}

#[gpui::test]
fn a_summary_of_a_project_with_its_commits(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[]);
    mount_projects(&mut rig, &["uno", "dos"]);
    rig.cx.run_until_parked();
    rig.ask_release();
    rig.app.update(rig.cx, |app, _| {
        let Some(Dialog::Release(state)) = &app.dialog else {
            panic!("no dialog");
        };
        let names: Vec<&str> = state.projects.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["dos", "uno", "Personal"]);
        assert!(!state.commits);
    });
    rig.tap_on("release-project-1");
    rig.app.read_with(rig.cx, |app, cx| {
        let Some(Dialog::Release(state)) = &app.dialog else {
            panic!("the dialog closed");
        };
        assert_eq!(state.project_name(), "uno");
        assert_eq!(state.from.read(cx).text(), "2026-02-08");
    });
    rig.make("3");
    assert!(rig.release_error().contains("No hay nada"));
    rig.app
        .update(rig.cx, |app, cx| app.release_commits(true, cx));
    rig.make("3");
    until(&rig.app, rig.cx, |app| app.dialog.is_none());
    let note = rig.read("Versiones/uno 3.md");
    assert!(
        note.ends_with("## Commits\n\n- cambio en uno\n- antiguo\n"),
        "{note}"
    );
}

#[gpui::test]
fn an_overdue_task_says_when_it_was_due(cx: &mut TestAppContext) {
    let files = [
        ("Tareas/Vieja.md", task_text(1, "todo", "due: 2026-03-01\n")),
        ("Tareas/Hoy.md", task_text(2, "todo", "due: 2026-03-10\n")),
    ];
    let mut rig = open(cx, &files);
    rig.show_day("2026-03-10");
    let data = rig.panel();
    assert_eq!(data.overdue[0].late.as_deref(), Some("1 mar"));
    assert_eq!(data.due[0].late, None);
    rig.cx.run_until_parked();
    assert!(rig.cx.debug_bounds("day-late-due-0").is_some());
    assert!(rig.cx.debug_bounds("day-late-due-1").is_none());
}
