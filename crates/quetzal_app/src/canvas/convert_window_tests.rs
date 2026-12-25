//! "Convertir en tareas" in the real window, on temporary folders.

use std::path::Path;
use std::time::Duration;

use eco_canvas::{Command, Editor, Element, Kind, Linear, Rect, Scene, Text};
use gpui::TestAppContext;
use quetzal_vault::{Card, Root, RootKind};
use serde_json::json;

use crate::app::{DepState, Status};
use crate::tasks::window_tests::{open, until, Rig};

const BOARD: &str = "Pizarras/Mapa.excalidraw";

fn boxed(id: &str, y: f64, words: &str, url: Option<&str>) -> Vec<Element> {
    let rect = Rect {
        x: 0.0,
        y,
        w: 160.0,
        h: 80.0,
    };
    let mut frame = Element::new(id.into(), Kind::Rectangle, rect);
    frame.link = url.map(str::to_owned);
    let tid = format!("{id}t");
    let mut value = frame.to_value();
    value["boundElements"] = json!([{"id": tid, "type": "text"}]);
    let frame = Element::from_value(value).unwrap();
    let text = Text {
        container: Some(id.into()),
        ..Text::new(words)
    };
    vec![
        frame,
        Element::new(tid.as_str().into(), Kind::Text(text), rect),
    ]
}

fn arrow(id: &str, from: &str, to: &str) -> Element {
    let mut line = Linear::line(vec![[0.0, 0.0], [0.0, 40.0]]);
    line.start = Some(eco_canvas::Binding::new(from.into(), 0.0, 1.0));
    line.end = Some(eco_canvas::Binding::new(to.into(), 0.0, 1.0));
    line.end_head = eco_canvas::Head::Arrow;
    let rect = Rect {
        x: 80.0,
        y: 80.0,
        w: 1.0,
        h: 40.0,
    };
    Element::new(id.into(), Kind::Arrow(line), rect)
}

fn board(elements: Vec<Element>) -> String {
    let mut editor = Editor::new(Scene::new(), 1);
    editor.apply(Command::Add(elements)).unwrap();
    editor.into_scene().to_json()
}

/// `a -> b`, and `c` alone.
fn three() -> Vec<Element> {
    let mut all = boxed("a", 0.0, "Diseñar", None);
    all.extend(boxed("b", 200.0, "Construir\ncon cuidado", None));
    all.extend(boxed("c", 400.0, "Probar", None));
    all.push(arrow("x", "a", "b"));
    all
}

fn rig<'a>(cx: &'a mut TestAppContext, elements: Vec<Element>, more: &[(&str, &str)]) -> Rig<'a> {
    let mut files = vec![(BOARD, board(elements))];
    files.extend(more.iter().map(|(n, t)| (*n, (*t).to_string())));
    let mut rig = open(cx, &files);
    // Nothing goes to the user's recycle bin.
    rig.app.update(rig.cx, |app, _| {
        app.canvas.recycle = |path| std::fs::remove_file(path);
    });
    rig.show(BOARD);
    until(&rig.app, rig.cx, |app| !app.board_index.is_empty());
    rig
}

impl Rig<'_> {
    fn preview(&mut self) {
        self.app.update(self.cx, |app, cx| {
            app.canvas.view.update(cx, |view, cx| {
                let all = view.editor().unwrap().scene().elements();
                let all = all.iter().map(|e| e.id.clone()).collect();
                view.set_selection(all, cx);
            });
            app.open_convert(cx);
        });
        until(&self.app, self.cx, |app| app.canvas.convert.is_some());
    }

    fn statuses(&mut self) -> Vec<(String, Status, bool)> {
        self.app.read_with(self.cx, |app, _| {
            let rows = &app.canvas.convert.as_ref().unwrap().rows;
            rows.iter()
                .map(|r| (r.piece.title.clone(), r.status, r.checked))
                .collect()
        })
    }

    fn states(&mut self) -> Vec<DepState> {
        self.app.read_with(self.cx, |app, _| {
            app.canvas.convert.as_ref().unwrap().dep_states()
        })
    }

    fn rename_row(&mut self, index: usize, title: &str) {
        self.app.update(self.cx, |app, cx| {
            let field = app.canvas.convert.as_ref().unwrap().rows[index]
                .field
                .clone();
            field.update(cx, |f, cx| f.set_text(title, cx));
        });
    }

    fn confirm_convert(&mut self) {
        self.app
            .update_in(self.cx, |app, window, cx| app.confirm_convert(window, cx));
        until(&self.app, self.cx, |app| {
            app.canvas.convert.as_ref().is_none_or(|c| !c.busy)
        });
    }

    fn cancel(&mut self) {
        self.app.update_in(self.cx, |app, window, cx| {
            app.close_convert(window, cx);
        });
    }

    fn tasks(&mut self) -> Vec<String> {
        let entries = std::fs::read_dir(self.vault.join("Tareas"));
        let mut names: Vec<String> = entries
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "md"))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn link_of(&mut self, id: &str) -> Option<String> {
        self.one(&id.into()).link.clone()
    }

    fn wait_until_indexed(&mut self, count: usize) {
        for _ in 0..500 {
            self.cx.run_until_parked();
            let found = self.app.read_with(self.cx, |app, _| {
                let vault = app.service.as_ref().unwrap().read();
                vault.notes().filter(|n| n.task().is_some()).count()
            });
            if found == count {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("never {count} tasks");
    }
}

#[gpui::test]
fn selected_shapes_become_tasks_with_links_and_dependencies(cx: &mut TestAppContext) {
    let mut rig = rig(cx, three(), &[]);
    rig.app.update(rig.cx, |app, cx| {
        app.canvas.view.update(cx, |view, cx| {
            let offers = |view: &crate::canvas::CanvasView| {
                let entries = view.menu_entries();
                entries
                    .into_iter()
                    .flatten()
                    .any(|e| e.0 == "convert-to-tasks")
            };
            view.set_selection(vec!["x".into()], cx);
            assert!(!offers(view), "an arrow is no task");
            view.set_selection(vec!["a".into()], cx);
            assert!(offers(view));
        });
    });
    rig.preview();
    assert_eq!(
        rig.statuses(),
        [
            ("Diseñar".into(), Status::New, true),
            ("Construir".into(), Status::New, true),
            ("Probar".into(), Status::New, true),
        ]
    );
    assert_eq!(rig.states(), [DepState::On]);
    rig.rename_row(0, "Diseñar la base");
    rig.app
        .update(rig.cx, |app, cx| app.check_convert(2, false, cx));
    rig.confirm_convert();
    assert_eq!(rig.tasks(), ["Construir.md", "Diseñar la base.md"]);
    let second = rig.read("Tareas/Construir.md");
    assert!(
        second.contains("blocked-by: [\"[[Diseñar la base]]\"]"),
        "{second}"
    );
    assert!(second.contains("status: todo") && second.contains("con cuidado"));
    assert!(second.contains("quetzal://canvas/Pizarras/Mapa.excalidraw"));
    let linked = rig.link_of("a").unwrap();
    assert!(linked.starts_with("quetzal://task/t-"), "{linked}");
    assert!(rig.link_of("b").is_some() && rig.link_of("c").is_none());
    rig.wait_file(BOARD, "quetzal://task/");

    // Links removed by hand: the tasks stay.
    rig.unlink("a");
    rig.unlink("b");
    assert!(rig.link_of("a").is_none() && rig.link_of("b").is_none());
    rig.settle_tasks();
    assert_eq!(rig.tasks().len(), 2);
    rig.wait_until_indexed(2);
    rig.preview();
    let offered = rig.statuses();
    assert_eq!(offered[0].1, Status::New, "it was renamed: not recognised");
    assert_eq!(offered[1], ("Construir".into(), Status::Similar, false));
    rig.cancel();

    // With the links back, nothing is created twice.
    rig.keys("ctrl-z ctrl-z");
    rig.settle_tasks();
    assert_eq!(rig.tasks().len(), 2);
    rig.preview();
    let again = rig.statuses();
    assert_eq!(again[0].1, Status::Created);
    assert_eq!(again[1].1, Status::Created);
    assert_eq!((again[2].1, again[2].2), (Status::New, true));
    rig.app
        .update(rig.cx, |app, cx| app.check_convert(0, true, cx));
    assert!(!rig.statuses()[0].2);
    rig.confirm_convert();
    assert_eq!(rig.tasks().len(), 3);
}

#[gpui::test]
fn dependencies_can_be_turned_off_and_cycles_are_never_created(cx: &mut TestAppContext) {
    let mut elements = three();
    elements.push(arrow("y", "b", "a"));
    elements.push(arrow("z", "b", "c"));
    let mut rig = rig(cx, elements, &[]);
    rig.preview();
    assert_eq!(
        rig.states(),
        [DepState::Cycle, DepState::Cycle, DepState::On]
    );
    rig.app
        .update(rig.cx, |app, cx| app.toggle_dependency(2, false, cx));
    assert_eq!(rig.states()[2], DepState::Off);
    rig.confirm_convert();
    assert_eq!(rig.tasks().len(), 3);
    for name in rig.tasks() {
        assert!(!rig.read(&format!("Tareas/{name}")).contains("blocked-by"));
    }
}

#[gpui::test]
fn a_failure_creates_nothing_and_says_why(cx: &mut TestAppContext) {
    // A file where the folder of the tasks goes.
    let mut rig = rig(cx, three(), &[("Tareas", "no es una carpeta")]);
    let before = rig.read(BOARD);
    rig.preview();
    rig.confirm_convert();
    let error = rig.app.read_with(rig.cx, |app, _| {
        app.canvas.convert.as_ref().unwrap().error.clone()
    });
    let error = error.unwrap();
    assert!(error.contains("No se creó ninguna"), "{error}");
    assert!(rig.link_of("a").is_none());
    assert_eq!(rig.read(BOARD), before);
    assert_eq!(rig.state(), (false, false, true));
}

#[gpui::test]
fn a_board_changed_on_disk_meanwhile_leaves_the_tasks_and_says_so(cx: &mut TestAppContext) {
    let mut rig = rig(cx, three(), &[]);
    rig.preview();
    // Someone else removes everything.
    std::fs::write(rig.vault.join(BOARD), board(boxed("z", 0.0, "Otra", None))).unwrap();
    rig.confirm_convert();
    assert_eq!(rig.tasks().len(), 3);
    until(&rig.app, rig.cx, |app| {
        app.notice.as_deref().is_some_and(|n| {
            n.contains("ya existen") || n.contains("se crearon") || n.contains("creadas")
        })
    });
    assert!(!rig.read(BOARD).contains("quetzal://task/"));
}

#[gpui::test]
fn list_lines_are_recognised_and_a_deleted_task_is_offered_again(cx: &mut TestAppContext) {
    let rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 160.0,
        h: 60.0,
    };
    let list = Element::new("l".into(), Kind::Text(Text::new("- Uno\n- Dos")), rect);
    let mut elements = vec![list];
    elements.extend(boxed("g", 200.0, "Ida", Some("quetzal://task/t-zzzzzz")));
    elements.extend(boxed("w", 400.0, "Web", Some("https://ejemplo.org")));
    let mut rig = rig(cx, elements, &[]);
    rig.preview();
    assert!(rig.statuses().iter().all(|r| r.1 == Status::New && r.2));
    rig.confirm_convert();
    assert_eq!(rig.tasks(), ["Dos.md", "Ida.md", "Uno.md", "Web.md"]);
    assert!(rig.link_of("l").unwrap().starts_with("quetzal://task/"));
    assert_ne!(rig.link_of("g").unwrap(), "quetzal://task/t-zzzzzz");
    assert_eq!(rig.link_of("w").unwrap(), "https://ejemplo.org");
    rig.wait_until_indexed(4);
    rig.preview();
    assert!(
        rig.statuses().iter().all(|r| r.1 == Status::Created),
        "{:?}",
        rig.statuses()
    );
    rig.cancel();
    std::fs::remove_file(rig.vault.join("Tareas/Ida.md")).unwrap();
    rig.wait_until_indexed(3);
    rig.preview();
    let again = rig.statuses();
    assert_eq!(again[2], ("Ida".into(), Status::New, true), "{again:?}");
}

#[gpui::test]
fn a_linked_shape_shows_the_status_of_its_task_live(cx: &mut TestAppContext) {
    let url = "quetzal://task/t-abc123";
    let task = "---\ntype: task\nid: t-abc123\nstatus: review\n---\n";
    let mut rig = rig(
        cx,
        boxed("a", 0.0, "Hacer", Some(url)),
        &[("Tareas/Hacer.md", task)],
    );
    let wait = |rig: &mut Rig, wanted: &str| {
        let view = rig.app.read_with(rig.cx, |app, _| app.canvas.view.clone());
        for _ in 0..500 {
            rig.cx.run_until_parked();
            let found = view.read_with(rig.cx, |v, _| match v.cards().get(url) {
                Some(Card::Found(info)) => info.status.clone(),
                Some(Card::Missing) => Some("falta".into()),
                None => None,
            });
            if found.as_deref() == Some(wanted) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("never {wanted}");
    };
    wait(&mut rig, "En revisión");
    let before = rig.read(BOARD);
    std::fs::write(
        rig.vault.join("Tareas/Hacer.md"),
        task.replace("review", "done"),
    )
    .unwrap();
    wait(&mut rig, "Hecha");
    std::fs::remove_file(rig.vault.join("Tareas/Hacer.md")).unwrap();
    wait(&mut rig, "falta");
    assert_eq!(rig.read(BOARD), before);
}

#[gpui::test]
fn the_board_of_a_project_offers_its_project_and_columns(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[("Nota.md", "x".to_string())]);
    let project = rig.dir.path().join("demo");
    let notes = project.join(".selachi/notes");
    let file = notes.join("pizarras/Plan.excalidraw");
    let columns = "---\ntype: board\ncolumns: [todo=Pendiente, done=Lista]\n---\n";
    for (path, text) in [
        (file.clone(), board(boxed("a", 0.0, "Hacer", None))),
        (notes.join("tareas/Tablero.md"), columns.to_string()),
    ] {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    until(&rig.app, rig.cx, |app| app.service.is_some());
    let name = "demo".to_string();
    rig.app.update(rig.cx, |app, _| {
        drop(
            app.service
                .as_ref()
                .unwrap()
                .mount(vec![Root::new(&notes, RootKind::SelachiProject { name })]),
        );
    });
    until(&rig.app, rig.cx, |app| {
        app.service
            .as_ref()
            .unwrap()
            .read()
            .board_at(&file)
            .is_some()
    });
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.open_canvas(file.clone(), window, cx);
    });
    until(&rig.app, rig.cx, |app| app.canvas.editing);
    for _ in 0..500 {
        rig.cx.run_until_parked();
        if rig.view(|v| v.editor().is_some()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    rig.preview();
    rig.app.read_with(rig.cx, |app, _| {
        let convert = app.canvas.convert.as_ref().unwrap();
        assert_eq!(convert.dest().name, "demo");
        assert_eq!(convert.column, "todo");
        assert_eq!(convert.dest().columns[0].1, "Pendiente");
    });
    rig.confirm_convert();
    let task = std::fs::read_to_string(notes.join("tareas/Hacer.md")).unwrap();
    assert!(
        task.contains("quetzal://canvas/pizarras/Plan.excalidraw"),
        "{task}"
    );
    assert!(!rig.vault.join("Tareas").exists());
    assert!(Path::new(&project).join(".selachi").exists());
}

#[gpui::test]
fn a_new_task_can_wait_for_one_that_exists(cx: &mut TestAppContext) {
    let task = "---\ntype: task\nid: t-abc123\nstatus: todo\n---\n";
    let mut elements = boxed("a", 0.0, "Antes", Some("quetzal://task/t-abc123"));
    elements.extend(boxed("b", 200.0, "Después", None));
    elements.push(arrow("x", "a", "b"));
    let mut rig = rig(cx, elements, &[("Tareas/Antes.md", task)]);
    rig.wait_until_indexed(1);
    rig.preview();
    assert_eq!(rig.states(), [DepState::On]);
    rig.confirm_convert();
    let made = rig.read("Tareas/Después.md");
    assert!(made.contains("blocked-by: [\"[[Antes]]\"]"), "{made}");
    assert_eq!(rig.read("Tareas/Antes.md"), task);
}

impl Rig<'_> {
    fn unlink(&mut self, id: &str) {
        let id = id.into();
        self.app.update(self.cx, |app, cx| {
            app.canvas
                .view
                .update(cx, |view, cx| view.set_link(id, None, cx));
        });
        self.cx.run_until_parked();
    }

    /// Waits for what the folder of the tasks was asked to do.
    fn settle_tasks(&mut self) {
        let dir = self.vault.join("Tareas");
        self.cx.run_until_parked();
        let done = self
            .app
            .update(self.cx, |app, _| app.tasks.writers.run(&dir, |_| ()));
        futures::executor::block_on(done).unwrap();
        self.cx.run_until_parked();
    }

    fn press(&mut self, keys: &str) {
        self.keys(keys);
        self.settle_tasks();
    }

    fn contents(&mut self) -> Vec<(String, String)> {
        self.tasks()
            .into_iter()
            .map(|name| {
                let text = self.read(&format!("Tareas/{name}"));
                (name, text)
            })
            .collect()
    }

    fn last_notice(&mut self) -> String {
        self.app
            .read_with(self.cx, |app, _| app.notice.clone().unwrap_or_default())
    }

    fn append(&mut self, name: &str, more: &str) {
        let path = self.vault.join("Tareas").join(name);
        let mut text = std::fs::read_to_string(&path).unwrap();
        text.push_str(more);
        std::fs::write(path, text).unwrap();
    }
}

fn converted(cx: &mut TestAppContext) -> Rig<'_> {
    let mut rig = rig(cx, three(), &[]);
    rig.preview();
    rig.confirm_convert();
    assert_eq!(rig.tasks(), ["Construir.md", "Diseñar.md", "Probar.md"]);
    rig
}

#[gpui::test]
fn undo_removes_the_tasks_and_redo_writes_them_again(cx: &mut TestAppContext) {
    let mut rig = converted(cx);
    let made = rig.contents();
    rig.press("ctrl-z");
    assert!(rig.tasks().is_empty(), "{:?}", rig.tasks());
    assert!(rig.link_of("a").is_none());
    rig.press("ctrl-shift-z");
    assert_eq!(rig.contents(), made);
    assert!(rig.link_of("a").is_some());
    rig.press("ctrl-z");
    assert!(rig.tasks().is_empty());
}

#[gpui::test]
fn a_changed_task_stays_and_the_notice_says_so(cx: &mut TestAppContext) {
    let mut rig = converted(cx);
    rig.append("Probar.md", "a mano\n");
    let changed = rig.read("Tareas/Probar.md");
    rig.press("ctrl-z");
    assert_eq!(rig.tasks(), ["Probar.md"]);
    let said = rig.last_notice();
    assert_eq!(said, "Se conservó 1 tarea: cambió desde que se creó.");
    rig.press("ctrl-shift-z");
    assert_eq!(rig.tasks().len(), 3);
    assert_eq!(rig.read("Tareas/Probar.md"), changed);
}

#[gpui::test]
fn what_stays_keeps_its_blockers(cx: &mut TestAppContext) {
    let mut rig = converted(cx);
    let outside =
        "---\ntype: task\nid: t-fuera1\nstatus: todo\nblocked-by: [\"[[Probar]]\"]\n---\n";
    std::fs::write(rig.vault.join("Tareas/Fuera.md"), outside).unwrap();
    rig.press("ctrl-z");
    assert_eq!(rig.tasks(), ["Fuera.md", "Probar.md"]);
    assert_eq!(
        rig.last_notice(),
        "Se conservó 1 tarea: bloquea otra tarea."
    );
    assert_eq!(rig.read("Tareas/Fuera.md"), outside);
    rig.press("ctrl-shift-z");

    // `Construir` waits for `Diseñar`, so it keeps it when it stays itself.
    std::fs::remove_file(rig.vault.join("Tareas/Fuera.md")).unwrap();
    rig.append("Construir.md", "a mano\n");
    rig.press("ctrl-z");
    assert_eq!(rig.tasks(), ["Construir.md", "Diseñar.md"]);
    assert_eq!(
        rig.last_notice(),
        "Se conservaron 2 tareas: 1 cambió desde que se creó, 1 bloquea otra tarea."
    );
}

#[gpui::test]
fn undoing_something_else_keeps_the_tasks(cx: &mut TestAppContext) {
    let mut rig = converted(cx);
    rig.app.update(rig.cx, |app, cx| {
        app.canvas.view.update(cx, |view, cx| {
            let more = Command::Add(boxed("z", 600.0, "Otra", None));
            view.apply(more, cx).unwrap();
        });
    });
    rig.press("ctrl-z");
    assert_eq!(rig.tasks().len(), 3);
    rig.press("ctrl-shift-z");
    assert_eq!(rig.tasks().len(), 3);
    rig.unlink("a");
    rig.settle_tasks();
    assert_eq!(rig.tasks().len(), 3);
    // The removal, the figure, and only then the conversion.
    rig.press("ctrl-z");
    rig.press("ctrl-z");
    assert_eq!(rig.tasks().len(), 3);
    rig.press("ctrl-z");
    assert!(rig.tasks().is_empty());
}

#[gpui::test]
fn tasks_of_list_lines_go_too(cx: &mut TestAppContext) {
    let rect = Rect {
        x: 0.0,
        y: 0.0,
        w: 160.0,
        h: 60.0,
    };
    let list = Element::new("l".into(), Kind::Text(Text::new("- Uno\n- Dos")), rect);
    let mut rig = rig(cx, vec![list], &[]);
    rig.preview();
    rig.confirm_convert();
    assert_eq!(rig.tasks(), ["Dos.md", "Uno.md"]);
    rig.press("ctrl-z");
    assert!(rig.tasks().is_empty());
    rig.press("ctrl-shift-z");
    assert_eq!(rig.tasks(), ["Dos.md", "Uno.md"]);
}

#[gpui::test]
fn quick_undo_and_redo_end_in_the_right_state(cx: &mut TestAppContext) {
    let mut rig = converted(cx);
    let made = rig.contents();
    rig.press("ctrl-z ctrl-shift-z ctrl-z");
    assert!(rig.tasks().is_empty());
    rig.press("ctrl-shift-z ctrl-z ctrl-shift-z");
    assert_eq!(rig.contents(), made);
}

#[gpui::test]
fn a_redo_never_writes_over_a_file(cx: &mut TestAppContext) {
    let mut rig = converted(cx);
    rig.press("ctrl-z");
    std::fs::write(rig.vault.join("Tareas/Probar.md"), "otra cosa").unwrap();
    rig.press("ctrl-shift-z");
    assert_eq!(rig.tasks().len(), 3);
    assert_eq!(rig.read("Tareas/Probar.md"), "otra cosa");
    assert!(
        rig.last_notice().contains("no se volvió a crear"),
        "{}",
        rig.last_notice()
    );
    rig.press("ctrl-z");
    assert_eq!(rig.read("Tareas/Probar.md"), "otra cosa");
}

#[gpui::test]
fn a_board_closed_meanwhile_forgets_the_tasks(cx: &mut TestAppContext) {
    let mut rig = converted(cx);
    rig.wait_file(BOARD, "quetzal://task/");
    rig.app.update(rig.cx, |app, cx| {
        app.canvas.view.update(cx, |view, cx| {
            assert!(view.flush(cx));
            view.close(cx);
        });
    });
    rig.show(BOARD);
    for _ in 0..500 {
        rig.cx.run_until_parked();
        if rig.view(|v| v.editor().is_some()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    rig.press("ctrl-z");
    assert_eq!(rig.tasks().len(), 3);
}
