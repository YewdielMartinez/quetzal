//! Boards in the real window (GPUI's headless test platform) on temporary folders.

use std::time::Duration;

use eco_canvas::{Command, Element, Kind, Rect, Scene};
use gpui::TestAppContext;

use crate::app::{Dialog, Nav};
use crate::tasks::window_tests::{open, until, Rig};

fn board_with_a_box() -> String {
    let mut editor = eco_canvas::Editor::new(Scene::new(), 1);
    editor.apply(Command::Add(vec![shape("first")])).unwrap();
    editor.into_scene().to_json()
}

fn shape(id: &str) -> Element {
    let rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 120.0,
        h: 80.0,
    };
    Element::new(id.into(), Kind::Rectangle, rect)
}

impl Rig<'_> {
    pub(super) fn canvases(&mut self) {
        self.app.update_in(self.cx, |app, window, cx| {
            app.go_to(Nav::Canvases, window, cx);
        });
        until(&self.app, self.cx, |app| app.canvas.loaded);
    }

    pub(super) fn open_board(&mut self, rel: &str) {
        until(&self.app, self.cx, |app| app.service.is_some());
        let path = self.vault.join(rel);
        self.app.update_in(self.cx, |app, window, cx| {
            app.open_canvas(path, window, cx);
        });
        self.cx.run_until_parked();
    }

    pub(super) fn add(&mut self, id: &str) {
        self.app.update(self.cx, |app, cx| {
            app.canvas.view.update(cx, |view, cx| {
                view.apply(Command::Add(vec![shape(id)]), cx).unwrap();
            });
        });
    }

    /// Lets the autosave pause pass.
    pub(super) fn pause(&mut self) {
        self.cx.executor().advance_clock(Duration::from_secs(5));
        self.cx.run_until_parked();
    }

    /// `(dirty, conflict, can be edited)`.
    pub(super) fn state(&mut self) -> (bool, bool, bool) {
        self.app.read_with(self.cx, |app, cx| {
            let view = app.canvas.view.read(cx);
            (view.is_dirty(), view.in_conflict(), view.editor().is_some())
        })
    }

    pub(super) fn confirm(&mut self, name: Option<&str>) {
        self.app.update_in(self.cx, |app, window, cx| {
            let field = match &app.dialog {
                Some(Dialog::NewCanvas { field, .. } | Dialog::RenameCanvas { field, .. }) => {
                    Some(field.clone())
                }
                Some(Dialog::DeleteCanvas { .. }) => None,
                _ => panic!("no dialog"),
            };
            if let (Some(field), Some(name)) = (field, name) {
                field.update(cx, |f, cx| f.set_text(name, cx));
            }
            app.confirm_dialog(window, cx);
        });
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn pizarras_lists_creates_renames_and_deletes(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[("Nota.md", "x".to_string())]);
    rig.canvases();
    assert!(rig
        .app
        .read_with(rig.cx, |app, _| app.canvas.rows.is_empty()));
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.canvas.recycle = |path| std::fs::remove_file(path);
        app.ask_new_canvas(window, cx);
    });
    rig.confirm(Some("Mapa"));
    assert!(rig.vault.join("Pizarras/Mapa.excalidraw").exists());
    until(&rig.app, rig.cx, |app| app.canvas.rows.len() == 1);
    rig.app.read_with(rig.cx, |app, cx| {
        assert!(app.board_shown() && app.current_nav() == Nav::Canvases);
        assert!(app.canvas.view.read(cx).editor().is_some());
    });

    // Renaming the open board keeps its unsaved change.
    rig.add("a");
    let path = rig.vault.join("Pizarras/Mapa.excalidraw");
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.ask_rename_canvas(path.clone(), window, cx);
    });
    rig.confirm(Some("Plano"));
    until(&rig.app, rig.cx, |app| app.canvas.rows[0].name == "Plano");
    assert!(rig.read("Pizarras/Plano.excalidraw").contains("\"a\""));
    rig.add("b");
    rig.pause();
    assert!(rig.read("Pizarras/Plano.excalidraw").contains("\"b\""));
    assert!(!path.exists());

    rig.app.update(rig.cx, |app, cx| {
        app.ask_delete_canvas(rig.vault.join("Pizarras/Plano.excalidraw"), cx);
    });
    rig.confirm(None);
    until(&rig.app, rig.cx, |app| app.canvas.rows.is_empty());
    assert!(!rig.vault.join("Pizarras/Plano.excalidraw").exists());
    assert!(rig.app.read_with(rig.cx, |app, _| !app.canvas.editing));
}

#[gpui::test]
fn changes_are_saved_after_a_pause_and_when_leaving(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[("Pizarras/a.excalidraw", board_with_a_box())]);
    rig.open_board("Pizarras/a.excalidraw");
    assert_eq!(rig.state(), (false, false, true));
    rig.add("one");
    assert!(rig.state().0);
    assert!(!rig.read("Pizarras/a.excalidraw").contains("\"one\""));
    rig.pause();
    assert!(!rig.state().0);
    assert!(rig.read("Pizarras/a.excalidraw").contains("\"one\""));

    // Leaving does not wait for the pause.
    rig.add("two");
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.go_to(Nav::Notes, window, cx);
    });
    rig.cx.run_until_parked();
    assert!(rig.read("Pizarras/a.excalidraw").contains("\"two\""));

    // Nor does closing the window.
    rig.add("three");
    assert!(rig.app.update(rig.cx, |app, cx| app.flush_all(cx)));
    assert!(rig.read("Pizarras/a.excalidraw").contains("\"three\""));
}

#[gpui::test]
fn a_change_on_disk_asks_which_to_keep(cx: &mut TestAppContext) {
    let original = board_with_a_box();
    let mut rig = open(cx, &[("Pizarras/a.excalidraw", original.clone())]);
    let file = rig.vault.join("Pizarras/a.excalidraw");
    rig.open_board("Pizarras/a.excalidraw");
    let theirs = original.replace("\"first\"", "\"theirs\"");

    rig.add("mine");
    std::fs::write(&file, &theirs).unwrap();
    rig.pause();
    assert_eq!(rig.state(), (true, true, true));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
    rig.app.update(rig.cx, |app, cx| {
        app.canvas
            .view
            .update(cx, |view, cx| view.resolve_conflict(true, cx));
    });
    rig.cx.run_until_parked();
    assert_eq!(rig.state(), (false, false, true));
    assert!(rig.read("Pizarras/a.excalidraw").contains("\"mine\""));

    rig.add("mine-again");
    std::fs::write(&file, &theirs).unwrap();
    rig.pause();
    assert!(rig.state().1);
    rig.app.update(rig.cx, |app, cx| {
        app.canvas
            .view
            .update(cx, |view, cx| view.resolve_conflict(false, cx));
    });
    rig.cx.run_until_parked();
    assert_eq!(rig.state(), (false, false, true));
    rig.app.read_with(rig.cx, |app, cx| {
        let editor = app.canvas.view.read(cx).editor().unwrap();
        assert!(editor.scene().get(&"theirs".into()).is_some());
    });
}

/// No pause and no activation: the vault watcher is what tells.
#[gpui::test]
fn what_an_agent_adds_shows_quietly_and_keeps_the_view(cx: &mut TestAppContext) {
    let original = board_with_a_box();
    let mut rig = open(cx, &[("Pizarras/a.excalidraw", original.clone())]);
    rig.open_board("Pizarras/a.excalidraw");
    let camera = rig.app.update(rig.cx, |app, cx| {
        app.canvas.view.update(cx, |view, cx| {
            view.zoom_to(3.0, cx);
            view.camera()
        })
    });
    let theirs = original.replace("\"first\"", "\"added-by-an-agent\"");
    std::fs::write(rig.vault.join("Pizarras/a.excalidraw"), theirs).unwrap();
    let added = |app: &crate::app::QuetzalApp, cx: &gpui::App| {
        let view = app.canvas.view.read(cx);
        view.editor()
            .is_some_and(|e| e.scene().get(&"added-by-an-agent".into()).is_some())
    };
    let mut seen = false;
    for _ in 0..1000 {
        rig.cx.run_until_parked();
        seen = rig.app.read_with(rig.cx, |app, cx| added(app, cx));
        if seen {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(seen);
    assert_eq!(rig.state(), (false, false, true));
    rig.app.read_with(rig.cx, |app, cx| {
        assert_eq!(app.canvas.view.read(cx).camera(), camera);
    });
}

#[gpui::test]
fn closing_in_a_conflict_keeps_a_copy(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[("Pizarras/a.excalidraw", board_with_a_box())]);
    rig.open_board("Pizarras/a.excalidraw");
    rig.add("mine");
    let file = rig.vault.join("Pizarras/a.excalidraw");
    let theirs = board_with_a_box().replace("first", "other");
    std::fs::write(&file, &theirs).unwrap();
    assert!(rig.app.update(rig.cx, |app, cx| app.flush_all(cx)));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), theirs);
    assert!(rig
        .read("Pizarras/a (sin guardar).excalidraw")
        .contains("\"mine\""));
}

#[gpui::test]
fn a_damaged_file_is_shown_as_such_and_left_alone(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[("Pizarras/roto.excalidraw", "{ no".to_string())]);
    rig.open_board("Pizarras/roto.excalidraw");
    rig.app.update(rig.cx, |app, cx| {
        app.canvas.view.update(cx, |view, cx| {
            assert!(view.error().is_some() && view.editor().is_none());
            assert!(view.apply(Command::Add(vec![shape("x")]), cx).is_err());
        });
        assert!(app.flush_all(cx));
    });
    rig.pause();
    assert_eq!(rig.read("Pizarras/roto.excalidraw"), "{ no");
}

#[gpui::test]
fn the_view_zooms_and_fits(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[("Pizarras/a.excalidraw", board_with_a_box())]);
    rig.open_board("Pizarras/a.excalidraw");
    rig.app.update(rig.cx, |app, cx| {
        app.canvas.view.update(cx, |view, cx| {
            view.zoom_to(100.0, cx);
            assert_eq!(view.camera().zoom, 30.0);
            view.fit(cx);
            assert_eq!(view.camera().zoom, 1.0);
        });
    });
}
