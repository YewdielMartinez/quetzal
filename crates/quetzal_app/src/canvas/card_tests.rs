//! Cards, links and everything that ties a board to the rest of the app, in the real window on
//! temporary folders.

use std::path::Path;

use eco_canvas::{Command, Direction, Editor, Element, Kind, NodeShape, NodeSpec, Rect, Scene};
use gpui::{Modifiers, TestAppContext};
use quetzal_vault::{Card, CardKind};

use super::link::{self, NewCard};
use crate::app::{Choice, Command as PaletteCommand, Dialog, Nav, PaletteKind};
use crate::graph::GraphEvent;
use crate::tasks::window_tests::{open, until, Rig};

const BOARD: &str = "Pizarras/Mapa.excalidraw";
const TASK: &str = "---\ntype: task\nid: t-abc123\nstatus: review\n---\ncuerpo\n";

fn rect(x: f64, y: f64) -> Rect {
    Rect {
        x,
        y,
        w: 160.0,
        h: 80.0,
    }
}

fn shape(id: &str, x: f64, url: Option<&str>) -> Element {
    let mut element = Element::new(id.into(), Kind::Rectangle, rect(x, 0.0));
    element.style.background_color = "#ffffff".into();
    element.style.fill_style = eco_canvas::FillStyle::Solid;
    element.link = url.map(str::to_owned);
    element
}

fn card(id: &str, url: &str, title: &str, at: [f64; 2]) -> Vec<Element> {
    let card = NewCard {
        link: url.into(),
        kind: "note",
        title: title.into(),
    };
    let measure = |line: &str, _: u32, size: f64| line.chars().count() as f64 * size * 0.5;
    let ids = [id.into(), format!("{id}t").as_str().into()];
    link::elements(&card, ids, [1, 2], at, &measure).unwrap()
}

fn board(elements: Vec<Element>) -> String {
    let mut editor = Editor::new(Scene::new(), 1);
    editor.apply(Command::Add(elements)).unwrap();
    editor.into_scene().to_json()
}

fn files(elements: Vec<Element>, more: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
    let mut files = vec![(BOARD, board(elements))];
    files.extend(more.iter().map(|(n, t)| (*n, (*t).to_string())));
    files
}

impl Rig<'_> {
    fn choose_hit(&mut self, label: &str) -> String {
        until(&self.app, self.cx, |app| {
            app.palette
                .as_ref()
                .is_some_and(|p| p.hits.iter().any(|h| h.label == label))
        });
        let hit = self.app.read_with(self.cx, |app, _| {
            let hits = &app.palette.as_ref().unwrap().hits;
            hits.iter().find(|h| h.label == label).unwrap().clone()
        });
        self.app.update_in(self.cx, |app, window, cx| {
            app.choose(hit.choice.clone(), window, cx);
        });
        self.cx.run_until_parked();
        hit.detail
    }

    fn card_of(&mut self, url: &str) -> Option<Card> {
        self.view(|v| v.cards().get(url).cloned())
    }

    fn wait_card(&mut self, url: &str, done: impl Fn(&Card) -> bool) {
        until(&self.app, self.cx, |app| {
            app.cards_asked() && app.service.is_some()
        });
        let view = self
            .app
            .read_with(self.cx, |app, _| app.canvas.view.clone());
        for _ in 0..500 {
            self.cx.run_until_parked();
            if view.read_with(self.cx, |v, _| v.cards().get(url).is_some_and(&done)) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("card {url} never got there: {:?}", self.card_of(url));
    }

    fn nav(&mut self) -> Nav {
        self.app.read_with(self.cx, |app, _| app.current_nav())
    }

    fn open_name(&mut self) -> Option<String> {
        self.view(|v| {
            v.path()
                .and_then(Path::file_stem)
                .map(|s| s.to_string_lossy().into())
        })
    }

    fn follow(&mut self, url: &str) {
        self.app.update_in(self.cx, |app, window, cx| {
            app.follow_link(url, window, cx);
        });
        self.cx.run_until_parked();
    }

    fn notes(&mut self) {
        self.app.update_in(self.cx, |app, window, cx| {
            app.go_to(Nav::Notes, window, cx);
        });
        self.cx.run_until_parked();
    }

    fn open_note_named(&mut self, title: &str) {
        until(&self.app, self.cx, |app| {
            app.index.iter().any(|e| e.title == title)
        });
        self.app.update_in(self.cx, |app, window, cx| {
            let id = app
                .index
                .iter()
                .find(|e| e.title == title)
                .unwrap()
                .id
                .clone();
            app.open_note(&id, window, cx);
        });
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn a_card_is_picked_with_at_shows_its_target_and_opens_it(cx: &mut TestAppContext) {
    let mut rig = open(cx, &files(Vec::new(), &[("Tareas/Hacer.md", TASK)]));
    rig.show(BOARD);
    until(&rig.app, rig.cx, |app| !app.index.is_empty());
    rig.keys("@");
    assert!(rig.app.read_with(rig.cx, |app, _| app
        .palette
        .as_ref()
        .is_some_and(|p| p.kind == PaletteKind::Card)));
    rig.choose_hit("Hacer");
    let made = rig.elements();
    assert_eq!(made.len(), 2);
    assert!(link::is_card(&made[0]));
    let url = "quetzal://task/t-abc123";
    assert_eq!(made[0].link.as_deref(), Some(url));
    assert_eq!(made[0].custom_data().unwrap()["quetzal"]["kind"], "task");
    rig.wait_card(url, |c| {
        matches!(c, Card::Found(i) if i.kind == CardKind::Task
            && i.status.as_deref() == Some("En revisión"))
    });
    // Enter opens it; its words are never typed over.
    rig.keys("enter");
    assert!(rig.view(|v| v.writing.is_none()));
    assert_eq!(rig.nav(), Nav::Tasks);
    rig.show(BOARD);
    rig.keys("t");
    rig.click(
        [made[0].center()[0], made[0].center()[1]],
        Modifiers::default(),
    );
    assert!(rig.view(|v| v.writing.is_none()));
    assert_eq!(rig.elements().len(), 2);
    // So does a double click.
    rig.keys("v");
    rig.double_click(made[0].center());
    until(&rig.app, rig.cx, |app| {
        app.tasks.open && app.tasks.detail.is_some()
    });
}

#[gpui::test]
fn card_titles_follow_the_vault_without_writing_the_board(cx: &mut TestAppContext) {
    let url = "quetzal://note/Idea.md";
    let elements = card("c", url, "Vieja", [0.0, 0.0]);
    let mut rig = open(cx, &files(elements, &[("Idea.md", "x")]));
    rig.show(BOARD);
    rig.wait_card(url, |c| matches!(c, Card::Found(i) if i.title == "Idea"));
    let before = rig.read(BOARD);
    std::fs::write(rig.vault.join("Idea.md"), "---\ntitle: Nueva idea\n---\nx").unwrap();
    rig.wait_card(
        url,
        |c| matches!(c, Card::Found(i) if i.title == "Nueva idea"),
    );
    std::fs::remove_file(rig.vault.join("Idea.md")).unwrap();
    rig.wait_card(url, |c| *c == Card::Missing);
    assert_eq!(rig.read(BOARD), before);
    assert_eq!(rig.state(), (false, false, true));
    // Opening a missing one goes nowhere.
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.open_board_link(url, window, cx);
    });
    rig.cx.run_until_parked();
    assert_eq!(rig.nav(), Nav::Canvases);
}

#[gpui::test]
fn hostile_links_are_never_opened_or_added(cx: &mut TestAppContext) {
    let bad = [
        "javascript:alert(1)",
        "file:///C:/Windows/System32/calc.exe",
        "\\\\servidor\\recurso\\x.exe",
        "[[\\\\servidor\\x]]",
        "vscode://file/x",
        "C:\\Windows\\notepad.exe",
    ];
    let mut elements: Vec<Element> = bad
        .iter()
        .enumerate()
        .map(|(i, url)| shape(&format!("e{i}"), i as f64 * 200.0, Some(url)))
        .collect();
    elements.push(shape("good", 1200.0, Some("https://ejemplo.org/a")));
    let mut rig = open(cx, &files(elements, &[("x.exe", "no")]));
    rig.show(BOARD);
    let ctrl = Modifiers {
        control: true,
        ..Modifiers::default()
    };
    let all = rig.elements();
    for (element, url) in all.iter().zip(bad) {
        rig.click(element.center(), ctrl);
        rig.double_click(element.center());
        rig.keys("escape");
        rig.app.update_in(rig.cx, |app, window, cx| {
            app.open_board_link(url, window, cx);
        });
        rig.cx.run_until_parked();
        assert_eq!(rig.cx.opened_url(), None, "{url}");
        assert_eq!(rig.nav(), Nav::Canvases, "{url}");
        let id = element.id.clone();
        rig.app.update(rig.cx, |app, cx| {
            app.canvas.view.update(cx, |view, cx| {
                view.set_selection(vec![id.clone()], cx);
                let ids: Vec<&str> = view
                    .menu_entries()
                    .into_iter()
                    .flatten()
                    .map(|e| e.0)
                    .collect();
                assert!(!ids.contains(&"open-link") && ids.contains(&"remove-link"));
                assert!(!view.set_link(id.clone(), Some(url), cx));
            });
        });
    }
    let good = all.last().unwrap();
    rig.click(good.center(), ctrl);
    assert_eq!(
        rig.cx.opened_url().as_deref(),
        Some("https://ejemplo.org/a")
    );
}

#[gpui::test]
fn links_are_added_and_removed_from_the_menu(cx: &mut TestAppContext) {
    let mut rig = open(cx, &files(vec![shape("a", 0.0, None)], &[]));
    rig.show(BOARD);
    let ask = |rig: &mut Rig, typed: &str| {
        let text = typed.to_string();
        rig.app.update_in(rig.cx, |app, window, cx| {
            if app.dialog.is_none() {
                app.ask_link("a".into(), window, cx);
            }
            let Some(Dialog::CanvasLink { field, .. }) = &app.dialog else {
                panic!("no dialog");
            };
            field.clone().update(cx, |f, cx| f.set_text(&text, cx));
            app.confirm_dialog(window, cx);
        });
        rig.cx.run_until_parked();
        rig.app.read_with(rig.cx, |app, _| app.dialog.is_some())
    };
    assert!(ask(&mut rig, "javascript:alert(1)"), "the dialog stays");
    assert_eq!(rig.one(&"a".into()).link, None);
    assert!(!ask(&mut rig, "https://ejemplo.org"));
    assert_eq!(
        rig.one(&"a".into()).link.as_deref(),
        Some("https://ejemplo.org")
    );
}

#[gpui::test]
fn notes_tasks_and_the_outside_open_a_board(cx: &mut TestAppContext) {
    let mut rig = open(cx, &files(Vec::new(), &[("Nota.md", "[[Mapa]]")]));
    rig.open_note_named("Nota");
    for url in [
        "note:Mapa",
        "note:Mapa.excalidraw",
        "app:quetzal://canvas/Pizarras/Mapa.excalidraw",
    ] {
        rig.notes();
        rig.follow(url);
        assert_eq!(rig.nav(), Nav::Canvases, "{url}");
        assert_eq!(rig.open_name().as_deref(), Some("Mapa"), "{url}");
    }
    rig.notes();
    rig.follow("note:No.excalidraw");
    assert_eq!(rig.nav(), Nav::Notes);
    assert!(!rig.vault.join("No.excalidraw.md").exists());
    let uri = "quetzal://canvas/Pizarras/Mapa.excalidraw?project=demo";
    let action = crate::eco::action_of_uri(uri).unwrap();
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.receive(action, None, window, cx);
    });
    rig.cx.run_until_parked();
    assert_eq!(rig.nav(), Nav::Canvases);
    rig.notes();
    let path = rig.vault.join(BOARD);
    rig.app.update_in(rig.cx, |app, window, cx| {
        let link = quetzal_vault::Link {
            kind: quetzal_vault::LinkKind::Enlaza,
            text: "[[Mapa]]".into(),
            target: quetzal_vault::LinkTarget::File(path),
        };
        app.open_link(&link, window, cx);
    });
    rig.cx.run_until_parked();
    assert_eq!(rig.nav(), Nav::Canvases);
}

#[gpui::test]
fn boards_are_searched_and_listed_where_they_point(cx: &mut TestAppContext) {
    let mut elements = card("c", "quetzal://note/Idea.md", "Idea", [0.0, 0.0]);
    elements.extend(card("k", "quetzal://task/t-abc123", "Hacer", [0.0, 200.0]));
    let mut far = Element::new("lejos".into(), Kind::Rectangle, rect(5000.0, 4000.0));
    far.seed = 3;
    elements.push(far);
    let mut editor = Editor::new(Scene::new(), 1);
    editor.apply(Command::Add(elements)).unwrap();
    let words = eco_canvas::Text {
        container: Some("lejos".into()),
        ..eco_canvas::Text::new("un quetzalcóatl escondido")
    };
    let words = Element::new("w".into(), Kind::Text(words), rect(5000.0, 4000.0));
    editor.apply(Command::Add(vec![words])).unwrap();
    let text = editor.into_scene().to_json();
    let mut rig = open(
        cx,
        &[
            (BOARD, text),
            ("Idea.md", "[[Mapa]] sobre el quetzalcóatl".to_string()),
            ("Tareas/Hacer.md", TASK.to_string()),
        ],
    );
    until(&rig.app, rig.cx, |app| !app.board_index.is_empty());

    // Search: the note first, then the board with the line that matched.
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.run_command(PaletteCommand::Search, window, cx);
        let input = app.palette.as_ref().unwrap().input.clone();
        input.update(cx, |f, cx| f.set_text("quetzalcóatl", cx));
        app.refresh_palette(cx);
    });
    until(&rig.app, rig.cx, |app| {
        app.palette.as_ref().is_some_and(|p| p.hits.len() == 2)
    });
    let order: Vec<bool> = rig.app.read_with(rig.cx, |app, _| {
        let hits = &app.palette.as_ref().unwrap().hits;
        hits.iter()
            .map(|h| matches!(h.choice, Choice::Board { .. }))
            .collect()
    });
    assert_eq!(order, [false, true]);
    let detail = rig.choose_hit("Mapa");
    assert!(detail.contains("escondido"));
    until(&rig.app, rig.cx, |app| app.canvas.editing);
    for _ in 0..200 {
        rig.cx.run_until_parked();
        if rig.view(|v| v.selection().len() == 1) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(rig.view(|v| v.selection().to_vec()), ["lejos".into()]);
    let middle = rig.view(|v| v.middle());
    assert!((middle[0] - 5080.0).abs() < 2.0 && (middle[1] - 4040.0).abs() < 2.0);

    // What the board links with.
    rig.app.update(rig.cx, |app, cx| app.toggle_board_links(cx));
    until(&rig.app, rig.cx, |app| app.canvas.side.is_some());
    let (from, to) = rig.app.read_with(rig.cx, |app, _| {
        let side = app.canvas.side.as_ref().unwrap();
        let from: Vec<String> = side.from.iter().map(|r| r.label.clone()).collect();
        let to: Vec<String> = side.to.iter().map(|r| r.label.clone()).collect();
        (from, to)
    });
    assert_eq!(from, ["Idea"]);
    assert_eq!(to, ["Idea", "Hacer"]);

    // "Vinculado desde" of the note and of the task.
    rig.open_note_named("Idea");
    until(&rig.app, rig.cx, |app| {
        app.context.as_ref().is_some_and(|c| c.boards.len() == 1)
    });
    rig.open_note_named("Hacer");
    until(&rig.app, rig.cx, |app| !app.task_boards_read().is_empty());
}

#[gpui::test]
fn renaming_a_note_keeps_what_is_not_saved_on_the_open_board(cx: &mut TestAppContext) {
    let elements = card("c", "quetzal://note/Idea.md", "Idea", [0.0, 0.0]);
    let mut rig = open(cx, &files(elements, &[("Idea.md", "x")]));
    rig.show(BOARD);
    until(&rig.app, rig.cx, |app| !app.index.is_empty());
    rig.add("sin-guardar");
    assert!(rig.state().0);
    rig.app.update(rig.cx, |app, cx| {
        let id = app
            .index
            .iter()
            .find(|e| e.title == "Idea")
            .unwrap()
            .id
            .clone();
        app.rename_note(id, "Plan B".into(), cx);
    });
    let url = "quetzal://note/Plan%20B.md";
    until(&rig.app, rig.cx, |app| {
        app.index.iter().any(|e| e.title == "Plan B")
    });
    for _ in 0..500 {
        rig.pause();
        let file = rig.read(BOARD);
        if file.contains(url) && file.contains("sin-guardar") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let file = rig.read(BOARD);
    assert!(file.contains(url) && file.contains("sin-guardar"), "{file}");
    assert!(file.contains("\"originalText\": \"Plan B\""));
    assert_eq!(rig.state(), (false, false, true));
    assert_eq!(rig.one(&"c".into()).link.as_deref(), Some(url));
    rig.wait_card(url, |c| matches!(c, Card::Found(i) if i.title == "Plan B"));
}

#[gpui::test]
fn renaming_a_board_rewrites_notes_and_boards(cx: &mut TestAppContext) {
    let url = "quetzal://canvas/Pizarras/Mapa.excalidraw";
    let other = board(card("c", url, "Mapa", [0.0, 0.0]));
    let mut rig = open(
        cx,
        &[
            (BOARD, board(Vec::new())),
            ("Pizarras/Otra.excalidraw", other),
            ("Nota.md", "[[Mapa]]".to_string()),
        ],
    );
    rig.canvases();
    until(&rig.app, rig.cx, |app| app.board_index.len() == 2);
    let path = rig.vault.join(BOARD);
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.ask_rename_canvas(path, window, cx);
    });
    rig.confirm(Some("Plan"));
    rig.wait_file("Nota.md", "[[Plan]]");
    rig.wait_file(
        "Pizarras/Otra.excalidraw",
        "canvas/Pizarras/Plan.excalidraw",
    );
}

/// What an agent's `add_to_canvas` leaves in the file.
fn agent_adds(path: &Path) {
    let (scene, seen) = eco_canvas::store::load(path).unwrap();
    let node = NodeSpec {
        key: "n".into(),
        label: "De un agente".into(),
        shape: NodeShape::Rectangle,
        link: None,
    };
    let made = eco_canvas::add(&scene, "claude", &[node], &[], Direction::default()).unwrap();
    let mut editor = Editor::new(scene, 7);
    editor.apply(Command::Add(made)).unwrap();
    eco_canvas::store::save(path, &seen, editor.scene()).unwrap();
}

#[gpui::test]
fn what_an_agent_adds_is_one_step_that_can_be_undone(cx: &mut TestAppContext) {
    let mut rig = open(cx, &files(Vec::new(), &[]));
    rig.show(BOARD);
    rig.add("mine");
    rig.pause();
    rig.wait_file(BOARD, "mine");
    until(&rig.app, rig.cx, |app| app.service.is_some());
    agent_adds(&rig.vault.join(BOARD));
    for _ in 0..500 {
        rig.cx.run_until_parked();
        if rig.elements().len() == 3 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(rig.elements().len(), 3);
    let notice = rig.app.read_with(rig.cx, |app, _| app.notice.clone());
    assert_eq!(notice.as_deref(), Some("Claude agregó 1 figura"));
    rig.keys("ctrl-z");
    assert_eq!(rig.elements().len(), 1);
    // The history from before is still there.
    assert!(rig.view(|v| v.can_undo() && v.can_redo()));
    rig.pause();
    until(&rig.app, rig.cx, |_| true);
    assert_eq!(rig.state(), (false, false, true));
    assert!(!rig
        .read(BOARD)
        .contains("De un agente\",\n      \"isDeleted\": false"));
    rig.keys("ctrl-shift-z");
    assert_eq!(rig.elements().len(), 3);
}

#[gpui::test]
fn the_graph_shows_boards_and_opens_them(cx: &mut TestAppContext) {
    let elements = card("c", "quetzal://note/Idea.md", "Idea", [0.0, 0.0]);
    let mut rig = open(cx, &files(elements, &[("Idea.md", "x")]));
    until(&rig.app, rig.cx, |app| !app.board_index.is_empty());
    rig.app
        .update_in(rig.cx, |app, window, cx| app.toggle_graph(window, cx));
    let graph = rig.app.read_with(rig.cx, |app, _| app.graph.clone());
    let boards = |rig: &mut Rig, want: usize| {
        for _ in 0..500 {
            rig.cx.run_until_parked();
            let found = graph.read_with(rig.cx, |g, _| g.board_nodes());
            if found.len() == want {
                return found;
            }
            rig.pause();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the graph never had {want} boards");
    };
    let found = boards(&mut rig, 1);
    let toggle = |rig: &mut Rig| {
        graph.update(rig.cx, |_, cx| {
            cx.emit(GraphEvent::Toggle(crate::graph::Pref::Boards));
        });
        rig.cx.run_until_parked();
    };
    toggle(&mut rig);
    assert!(!rig
        .app
        .read_with(rig.cx, |app, _| app.settings.graph.boards));
    boards(&mut rig, 0);
    toggle(&mut rig);
    let found_again = boards(&mut rig, 1);
    assert_eq!(found, found_again);
    graph.update(rig.cx, |g, cx| g.activate(found[0].clone(), cx));
    rig.cx.run_until_parked();
    assert_eq!(rig.nav(), Nav::Canvases);
    assert_eq!(rig.open_name().as_deref(), Some("Mapa"));
}
