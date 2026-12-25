//! The frame of the window: the sidebar's places, the file tree and the header's rows.

use gpui::{px, size, TestAppContext};

use super::{open, task_text, until, Rig};
use crate::app::{Command, Effect, Nav};
use crate::settings::FrameStyle;
use crate::tree::{FileRef, RowKind};

fn files() -> Vec<(&'static str, String)> {
    vec![
        ("Tareas/Uno.md", task_text(1, "todo", "")),
        ("Tareas/adjuntos/t-000001/boceto.txt", "boceto".into()),
        (
            "Planes/Plan de lanzamiento.md",
            "---\ntype: plan\n---\npasos\n".into(),
        ),
        ("Ideas.md", "ideas".into()),
    ]
}

impl Rig<'_> {
    fn labels(&mut self) -> Vec<String> {
        self.app.read_with(self.cx, |app, _| {
            app.rows.iter().map(|r| r.label.clone()).collect()
        })
    }

    fn go(&mut self, nav: Nav) {
        self.app
            .update_in(self.cx, |app, window, cx| app.go_to(nav, window, cx));
        self.cx.run_until_parked();
        assert_eq!(self.app.read_with(self.cx, |a, _| a.current_nav()), nav);
    }

    fn listed(&mut self) {
        until(&self.app, self.cx, |app| !app.rows.is_empty());
    }
}

#[gpui::test]
fn the_places_replace_each_other_with_or_without_the_sidebar(cx: &mut TestAppContext) {
    let mut rig = open(cx, &files());
    rig.listed();
    for hidden in [false, true] {
        rig.app.update(rig.cx, |app, _| app.sidebar_open = !hidden);
        for nav in [Nav::Tasks, Nav::Plans, Nav::Graph, Nav::Notes, Nav::Plans] {
            rig.go(nav);
        }
    }
    until(&rig.app, rig.cx, |app| app.planning.loaded);
    let id = rig.app.read_with(rig.cx, |app, _| {
        let titles: Vec<&str> = app.planning.rows.iter().map(|p| p.title.as_str()).collect();
        assert_eq!(titles, ["Plan de lanzamiento"]);
        app.planning.rows[0].id.clone()
    });
    // Opening a plan leaves the list for the note.
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.open_note(&id, window, cx);
    });
    rig.cx.run_until_parked();
    rig.app.read_with(rig.cx, |app, _| {
        assert_eq!(app.current_nav(), Nav::Notes);
        assert_eq!(app.tabs.items().len(), 1);
    });
    for (command, nav) in [
        (Command::GoPlans, Nav::Plans),
        (Command::GoNotes, Nav::Notes),
    ] {
        rig.app.update_in(rig.cx, |app, window, cx| {
            app.run_command(command, window, cx);
        });
        assert_eq!(rig.app.read_with(rig.cx, |a, _| a.current_nav()), nav);
    }
}

#[gpui::test]
fn task_files_stay_out_of_the_tree_until_asked_and_still_open(cx: &mut TestAppContext) {
    let mut rig = open(cx, &files());
    rig.listed();
    let shown = rig.labels();
    assert!(!shown
        .iter()
        .any(|l| l == "Uno" || l == "boceto" || l == "Tareas"));
    assert!(shown.iter().any(|l| l == "Ideas"));

    let change = |rig: &mut Rig, on| {
        rig.app.update_in(rig.cx, |app, window, cx| {
            app.change_settings(Effect::Tree, window, cx, |s| s.show_task_files = on);
        });
    };
    change(&mut rig, true);
    assert!(rig.labels().iter().any(|l| l == "Uno"));
    let attachment = rig.app.read_with(rig.cx, |app, _| {
        app.rows.iter().find_map(|r| match &r.kind {
            RowKind::File(FileRef::Note { id, .. }) if r.label == "boceto" => Some(id.clone()),
            _ => None,
        })
    });
    change(&mut rig, false);
    // Hidden only from the tree: the index keeps it and it still opens.
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.open_note(&attachment.unwrap(), window, cx);
    });
    rig.cx.run_until_parked();
    rig.app.read_with(rig.cx, |app, _| {
        assert_eq!(app.tabs.active().unwrap().title, "boceto");
    });
    assert!(!rig.labels().iter().any(|l| l == "boceto"));
}

#[gpui::test]
fn the_header_takes_one_row_when_wide_and_two_when_narrow(cx: &mut TestAppContext) {
    let mut rig = open(cx, &files());
    rig.board();
    let height = |rig: &mut Rig, width: f32| {
        rig.cx.simulate_resize(size(px(width), px(700.0)));
        rig.cx.run_until_parked();
        let bounds = rig.cx.debug_bounds("task-header").unwrap();
        f32::from(bounds.size.height)
    };
    for style in [FrameStyle::Panels, FrameStyle::Flat] {
        rig.app.update_in(rig.cx, |app, window, cx| {
            app.change_settings(Effect::Save, window, cx, |s| s.frame = style);
        });
        // One row of 32 px controls, or two with their gap, and the padding.
        assert_eq!(height(&mut rig, 1125.0), 48.0, "{style:?}");
        assert_eq!(height(&mut rig, 654.0), 88.0, "{style:?}");
    }
}
