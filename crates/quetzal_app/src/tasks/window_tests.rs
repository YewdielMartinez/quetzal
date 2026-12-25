//! The task views in the real window (GPUI's headless test platform) on temporary folders.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eco_link::{request_channel, Request};
use gpui::{Entity, TestAppContext, VisualTestContext};
use mk_ui::KanbanMove;
use quetzal_vault::{Root, RootKind, Vault};

use super::load::tests::{task_text, write};
use super::model::{self, PERSONAL};
use super::{load, Pick, TaskView};
use crate::app::{bind_keys, Boot, LinkBoot, QuetzalApp};
use crate::bridge::Bridge;
use crate::settings::Settings;

mod board;
mod frame;

pub(crate) struct Rig<'a> {
    pub app: Entity<QuetzalApp>,
    pub cx: &'a mut VisualTestContext,
    pub vault: PathBuf,
    pub dir: tempfile::TempDir,
}

/// Runs the app until `done`; the vault and the writers work on their own threads.
pub(crate) fn until(
    app: &Entity<QuetzalApp>,
    cx: &mut VisualTestContext,
    done: impl Fn(&QuetzalApp) -> bool,
) {
    for _ in 0..1000 {
        cx.run_until_parked();
        if app.read_with(cx, |app, _| done(app)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out");
}

pub(crate) fn open<'a>(cx: &'a mut TestAppContext, files: &[(&str, String)]) -> Rig<'a> {
    open_with(cx, files, |_| Settings::default())
}

/// [`open`] with settings that may name files of the vault.
pub(crate) fn open_with<'a>(
    cx: &'a mut TestAppContext,
    files: &[(&str, String)],
    settings: impl FnOnce(&Path) -> Settings,
) -> Rig<'a> {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    for (name, body) in files {
        write(vault.join(name), body);
    }
    cx.update(|cx| {
        mk_ui::init(cx);
        bind_keys(cx);
    });
    let boot = Boot {
        data_dir: dir.path().join("data"),
        vault_dir: vault.clone(),
        auto_mount: false,
        custom_vault: false,
        custom_data_dir: false,
        settings: settings(&vault),
        warning: None,
        open_settings: None,
        open_graph: None,
        open_completion: false,
        link: LinkBoot {
            listening: None,
            bridge: Bridge::new(Some(dir.path())),
            uri: None,
        },
    };
    let (app, cx) = cx.add_window_view(|window, cx| QuetzalApp::new(boot, window, cx));
    until(&app, cx, |app| app.service.is_some());
    Rig {
        app,
        cx,
        vault,
        dir,
    }
}

impl Rig<'_> {
    fn board(&mut self) {
        self.app.update_in(self.cx, |app, window, cx| {
            app.open_tasks(Some(TaskView::Board), window, cx);
        });
        until(&self.app, self.cx, |app| app.tasks.loaded);
    }

    fn item(&mut self, title: &str) -> Option<super::model::Item> {
        self.app.read_with(self.cx, |app, _| {
            app.tasks
                .layout
                .items
                .iter()
                .find(|i| i.task.title == title)
                .cloned()
        })
    }

    fn open_task(&mut self, title: &str) {
        let found = self.item(title).unwrap();
        self.app.update_in(self.cx, |app, window, cx| {
            app.open_detail(found.task, window, cx);
        });
        self.cx.run_until_parked();
    }

    pub fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.vault.join(rel)).unwrap_or_default()
    }

    pub fn wait_file(&mut self, rel: &str, has: &str) {
        let path = self.vault.join(rel);
        until(&self.app, self.cx, |_| {
            std::fs::read_to_string(&path).is_ok_and(|t| t.contains(has))
        });
    }

    fn card(&mut self, title: &str) -> gpui::SharedString {
        let id = self.item(title).unwrap().task.id;
        id.to_string().into()
    }
}

fn two_tasks() -> Vec<(&'static str, String)> {
    vec![
        ("Tareas/Uno.md", task_text(1, "todo", "")),
        ("Tareas/Dos.md", task_text(2, "done", "")),
        ("Tareas/Rara.md", task_text(3, "esperando", "")),
    ]
}

#[gpui::test]
fn board_shows_moves_and_adds_tasks(cx: &mut TestAppContext) {
    let mut rig = open(cx, &two_tasks());
    rig.board();
    rig.app.read_with(rig.cx, |app, _| {
        let ids: Vec<&str> = app
            .tasks
            .layout
            .columns
            .iter()
            .map(|c| c.id.as_str())
            .collect();
        assert_eq!(ids, ["todo", "in-progress", "review", "done", model::OTHER]);
    });

    let (card, after) = (rig.card("Uno"), rig.card("Dos"));
    let moved = KanbanMove {
        card,
        from: "todo".into(),
        to: "done".into(),
        before: None,
        after: Some(after),
    };
    rig.app.update(rig.cx, |app, cx| app.move_card(&moved, cx));
    // Shown before the file is written.
    assert_eq!(rig.item("Uno").unwrap().task.status, "done");
    rig.wait_file("Tareas/Uno.md", "status: done");
    assert!(rig.read("Tareas/Uno.md").contains("order: -998"));

    rig.app.update_in(rig.cx, |app, window, cx| {
        app.start_quick_add("review", window, cx);
        let field = app.tasks.quick.as_ref().unwrap().field.clone();
        field.update(cx, |f, cx| f.set_text("Nueva desde el tablero", cx));
        app.confirm_quick_add(cx);
    });
    rig.wait_file("Tareas/Nueva desde el tablero.md", "status: review");
    until(&rig.app, rig.cx, |app| app.tasks.layout.items.len() == 4);
}

#[gpui::test]
fn a_failed_write_is_taken_back(cx: &mut TestAppContext) {
    let mut rig = open(cx, &two_tasks());
    rig.board();
    let id = rig.item("Uno").unwrap().task.id;
    let dir = rig.vault.join("Tareas");
    std::fs::remove_file(dir.join("Uno.md")).unwrap();
    rig.app.update(rig.cx, |app, cx| {
        let patch = eco_tasks::TaskPatch {
            status: Some("done".into()),
            ..Default::default()
        };
        app.patch_task(dir, id, patch, cx);
    });
    until(&rig.app, rig.cx, |app| {
        app.tasks
            .layout
            .items
            .iter()
            .all(|i| i.task.title != "Uno" || i.task.status == "todo")
    });
}

#[gpui::test]
fn detail_saves_the_description_and_keeps_typed_text_on_a_disk_change(cx: &mut TestAppContext) {
    let mut rig = open(cx, &two_tasks());
    rig.board();
    rig.open_task("Uno");
    let editor = rig.app.read_with(rig.cx, |app, _| {
        app.tasks.detail.as_ref().unwrap().editor.clone()
    });
    rig.app.update_in(rig.cx, |_, window, cx| {
        use gpui::Focusable as _;
        window.focus(&editor.focus_handle(cx));
        editor.update(cx, |f, cx| f.set_caret(f.text().len(), cx));
    });
    rig.cx.run_until_parked();
    // The same writing helps as a note: Enter goes on with the list.
    rig.cx.simulate_input("\n- [ ] paso");
    rig.cx.simulate_keystrokes("enter");
    let text = editor.read_with(rig.cx, |f, _| f.text().to_string());
    assert!(text.ends_with("- [ ] paso\n- [ ] "), "{text:?}");
    rig.cx.simulate_input("otro");
    rig.app.update(rig.cx, |app, cx| app.save_detail(cx));
    rig.wait_file("Tareas/Uno.md", "- [ ] otro");
    until(&rig.app, rig.cx, |app| {
        app.tasks
            .layout
            .items
            .iter()
            .any(|i| i.progress == Some((0, 2)))
    });

    // Typing, and the file changes underneath before the autosave.
    rig.cx.simulate_input(" mío");
    let disk = task_text(1, "todo", "").replace("cuerpo", "cambiado por fuera");
    std::fs::write(rig.vault.join("Tareas/Uno.md"), disk).unwrap();
    rig.app.update(rig.cx, |app, cx| app.save_detail(cx));
    until(&rig.app, rig.cx, |app| {
        app.tasks.detail.as_ref().unwrap().doc.in_conflict()
    });
    let text = editor.read_with(rig.cx, |f, _| f.text().to_string());
    assert!(text.contains("otro mío"), "{text:?}");
    assert!(rig.read("Tareas/Uno.md").contains("cambiado por fuera"));
    // Leaving waits for the choice.
    rig.app.update_in(rig.cx, |app, window, cx| {
        assert!(!app.close_detail(window, cx));
        app.resolve_task_conflict(true, cx);
    });
    rig.wait_file("Tareas/Uno.md", "otro mío");
}

#[gpui::test]
fn renaming_approving_and_returning(cx: &mut TestAppContext) {
    let mut rig = open(
        cx,
        &[
            ("Tareas/Vieja.md", task_text(1, "review", "")),
            ("Tareas/Otra.md", task_text(2, "review", "")),
            ("Enlaza.md", "ver [[Vieja]]".to_string()),
        ],
    );
    rig.board();
    rig.open_task("Vieja");
    rig.app.update(rig.cx, |app, cx| {
        let title = app.tasks.detail.as_ref().unwrap().title.clone();
        title.update(cx, |f, cx| f.set_text("Con nombre nuevo", cx));
        app.commit_title(cx);
    });
    rig.wait_file("Enlaza.md", "[[Con nombre nuevo]]");
    until(&rig.app, rig.cx, |app| {
        app.tasks
            .detail
            .as_ref()
            .is_some_and(|d| d.task.path.ends_with("Con nombre nuevo.md") && !d.missing)
    });
    rig.app.update(rig.cx, |app, cx| app.approve_task(cx));
    rig.wait_file("Tareas/Con nombre nuevo.md", "status: done");

    rig.open_task("Otra");
    rig.app.update(rig.cx, |app, cx| {
        let comment = app.tasks.detail.as_ref().unwrap().comment.clone();
        comment.update(cx, |f, cx| f.set_text("falta la prueba", cx));
        app.return_task(cx);
    });
    rig.wait_file("Tareas/Otra.md", "status: todo");
    assert!(rig
        .read("Tareas/Otra.md")
        .contains("Devuelta: falta la prueba"));
}

#[gpui::test]
fn attaching_a_file_and_taking_a_claim_back(cx: &mut TestAppContext) {
    let claimed = "agent: claude\nclaimed: 2020-01-01T00:00:00Z\n";
    let mut rig = open(cx, &[("Tareas/A.md", task_text(1, "in-progress", claimed))]);
    let file = rig.dir.path().join("nota.txt");
    std::fs::write(&file, "datos").unwrap();
    rig.board();
    rig.open_task("A");
    rig.app.update(rig.cx, |app, cx| app.attach_file(file, cx));
    rig.wait_file("Tareas/A.md", "[[Tareas/adjuntos/t-000001/nota.txt]]");
    assert!(rig
        .vault
        .join("Tareas/adjuntos/t-000001/nota.txt")
        .is_file());
    rig.app.update(rig.cx, |app, cx| app.release_task(cx));
    rig.wait_file("Tareas/A.md", "status: todo");
    assert!(!rig.read("Tareas/A.md").contains("claimed:"));
}

#[gpui::test]
fn a_checkbox_line_becomes_a_task(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[("Lista.md", "- [ ] Comprar pan\n".to_string())]);
    rig.app.update_in(rig.cx, |app, window, cx| {
        let id = app.service.as_ref().unwrap().read().resolve_link("Lista");
        app.open_note(&id.unwrap(), window, cx);
        app.convert_to_task(cx);
    });
    rig.wait_file("Tareas/Comprar pan.md", "type: task");
    until(&rig.app, rig.cx, |app| {
        app.tasks.open || app.tabs.active().is_some()
    });
    let editor = rig
        .app
        .read_with(rig.cx, |app, _| app.tabs.active().unwrap().editor.clone());
    for _ in 0..500 {
        rig.cx.run_until_parked();
        if editor.read_with(rig.cx, |f, _| f.text().contains("- [[Comprar pan]]")) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // The autosave waits for its pause.
    rig.app.update(rig.cx, |app, cx| app.save_active(cx));
    rig.wait_file("Lista.md", "- [[Comprar pan]]");
    // A task note opens as a task.
    rig.app.update_in(rig.cx, |app, window, cx| {
        let id = app
            .service
            .as_ref()
            .unwrap()
            .read()
            .resolve_link("Comprar pan");
        app.open_note(&id.unwrap(), window, cx);
        assert!(app.tasks.open && app.tasks.detail.is_some());
    });
}

#[gpui::test]
fn board_settings_create_the_file_only_when_saved(cx: &mut TestAppContext) {
    let mut rig = open(cx, &two_tasks());
    rig.board();
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.open_board_settings(window, cx);
    });
    assert!(!rig.vault.join("Tareas/Tablero.md").exists());
    rig.app.update(rig.cx, |app, cx| {
        let new = app.tasks.form.as_ref().unwrap().new_column.clone();
        new.update(cx, |f, cx| f.set_text("Esperando", cx));
        app.add_column(cx);
        // "Hecha" goes: its tasks move to "Otras".
        app.remove_column(3, cx);
        app.set_board_done(true, cx);
        app.save_board_settings(cx);
    });
    rig.wait_file("Tareas/Tablero.md", "on-finish: done");
    assert!(rig.read("Tareas/Tablero.md").contains("project: personal"));
    until(&rig.app, rig.cx, |app| {
        app.tasks.form.is_none()
            && app
                .tasks
                .layout
                .columns
                .iter()
                .any(|c| c.id == "esperando" && c.cards.len() == 1)
    });
    rig.app.read_with(rig.cx, |app, _| {
        let other = app.tasks.layout.columns.last().unwrap();
        assert_eq!((other.id.as_str(), other.cards.len()), (model::OTHER, 1));
    });
}

#[gpui::test]
fn another_app_creates_tasks_only_in_mounted_places(cx: &mut TestAppContext) {
    let mut rig = open(cx, &[]);
    let project = rig.dir.path().join("demo");
    std::fs::create_dir_all(project.join(".selachi/notes")).unwrap();
    let elsewhere = rig.dir.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let service = rig
        .app
        .read_with(rig.cx, |app, _| app.service.clone().unwrap());
    let mounted = service.mount(vec![Root::new(
        project.join(".selachi/notes"),
        RootKind::SelachiProject {
            name: "demo".into(),
        },
    )]);
    futures::executor::block_on(mounted).unwrap();

    let send = |rig: &mut Rig, place: &Path, title: &str| {
        let (handler, requests) = request_channel(Duration::from_secs(20));
        let request = Request::CreateTask {
            project: Some(place.to_string_lossy().into_owned()),
            title: title.into(),
            body: "detalle".into(),
            links: vec!["dronte://query/7".into()],
            priority: Some("high".into()),
        };
        let thread = std::thread::spawn(move || eco_link::Handler::handle(&handler, request));
        let incoming = requests.recv_blocking().unwrap();
        rig.app.update_in(rig.cx, |app, window, cx| {
            let action = crate::eco::action_of(incoming.request).unwrap();
            app.receive(action, Some(incoming.responder), window, cx);
        });
        until(&rig.app, rig.cx, |_| thread.is_finished());
        thread.join().unwrap()
    };
    let reply = send(&mut rig, &elsewhere, "Fuera");
    assert!(matches!(reply, eco_link::Reply::Ack { ok: false, .. }));
    assert!(!elsewhere.join(".selachi").exists());

    let reply = send(&mut rig, &project, "Desde Selachi");
    let eco_link::Reply::Ack { ok, message } = reply else {
        panic!("expected an ack");
    };
    assert!(ok && message.starts_with("quetzal://task/t-"), "{message}");
    let text = std::fs::read_to_string(project.join(".selachi/notes/tareas/Desde Selachi.md"));
    let text = text.unwrap();
    assert!(text.contains("priority: high") && text.contains("dronte://query/7"));
    assert!(project.join(".selachi/project.json").is_file());

    // And its link opens it.
    rig.app.update_in(rig.cx, |app, window, cx| {
        let action = crate::eco::action_of_uri(&message).unwrap();
        app.receive(action, None, window, cx);
        assert!(app.tasks.detail.is_some());
    });
}

/// `cargo test --release -p quetzal_app -- --ignored --nocapture board_with_1000`
#[gpui::test]
#[ignore = "a measurement"]
fn board_with_1000_tasks(cx: &mut TestAppContext) {
    let statuses = ["todo", "in-progress", "review", "done"];
    let files: Vec<(String, String)> = (0..1000)
        .map(|n| {
            let text = task_text(
                n,
                statuses[n as usize % 4],
                "tags: [a, b]\npriority: high\n",
            );
            (
                format!("Tareas/Tarea {n}.md"),
                text + "- [ ] uno\n- [x] dos\n",
            )
        })
        .collect();
    let files: Vec<(&str, String)> = files.iter().map(|(a, b)| (a.as_str(), b.clone())).collect();
    let mut rig = open(cx, &files);

    let index = Vault::open(vec![Root::new(&rig.vault, RootKind::Vault)]).unwrap();
    let start = Instant::now();
    let data = load::load(&index, &rig.vault);
    let loaded = start.elapsed();
    assert_eq!(data.items.len(), 1000);

    let mut opens = Vec::new();
    let mut layouts = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        rig.board();
        rig.cx.run_until_parked();
        opens.push(start.elapsed());
        let start = Instant::now();
        rig.app.update(rig.cx, |app, cx| app.relayout(cx));
        layouts.push(start.elapsed());
        rig.app.update_in(rig.cx, |app, window, cx| {
            app.close_tasks(window, cx);
            app.tasks.loaded = false;
        });
        rig.cx.run_until_parked();
    }
    opens.sort();
    layouts.sort();
    println!(
        "load {loaded:?}; open board with first frame (median of 5) {:?}; layout and frame {:?}; \
         scope {PERSONAL}",
        opens[2], layouts[2]
    );
}

#[gpui::test]
fn subtasks_and_tags_edit_the_task_file(cx: &mut TestAppContext) {
    let body = task_text(1, "todo", "")
        .replace("cuerpo", "- [ ] uno")
        .replace('\n', "\r\n");
    let mut rig = open(cx, &[("Tareas/A.md", body)]);
    rig.board();
    rig.open_task("A");
    rig.app.update(rig.cx, |app, cx| app.toggle_subtask(0, cx));
    rig.wait_file("Tareas/A.md", "- [x] uno\r\n");
    println!("{:?}", rig.read("Tareas/A.md"));
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.open_picker(Pick::Subtask, window, cx);
        let picker = app.tasks.detail.as_ref().unwrap().picker.as_ref();
        let field = picker.unwrap().field.clone();
        field.update(cx, |f, cx| f.set_text("dos", cx));
        app.add_subtask(cx);
    });
    rig.wait_file("Tareas/A.md", "- [x] uno\r\n- [ ] dos");
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.open_picker(Pick::Tag, window, cx);
        app.pick("nueva".into(), window, cx);
    });
    rig.wait_file("Tareas/A.md", "nueva");
    rig.app
        .update(rig.cx, |app, cx| app.remove_tag("nueva", cx));
    until(&rig.app, rig.cx, |app| {
        app.tasks
            .detail
            .as_ref()
            .is_some_and(|d| d.task.tags.is_empty())
    });
}
