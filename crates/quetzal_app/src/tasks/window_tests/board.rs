//! Window tests of the board: grouping, reset, hidden columns, moves and drags.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use eco_tasks::GroupBy;
use gpui::{point, px, Bounds, Modifiers, MouseButton, Pixels, Point, TestAppContext};
use mk_ui::KanbanMove;

use super::super::load::tests::task_text;
use super::{open, two_tasks, until, Rig};
use crate::app::QuetzalApp;
use crate::tasks::grouping;

#[gpui::test]
fn regrouping_saves_the_board_and_a_move_changes_only_that_property(cx: &mut TestAppContext) {
    let mut rig = open(cx, &two_tasks());
    rig.board();
    rig.app.update(rig.cx, |app, cx| {
        app.set_group_by(GroupBy::Priority, cx);
        // At once, before the file is written.
        assert_eq!(app.tasks.layout.columns.len(), 5);
    });
    rig.wait_file("Tareas/Tablero.md", "group-by: priority");
    assert!(rig.read("Tareas/Tablero.md").contains("project: personal"));
    let card = rig.card("Uno");
    let moved = KanbanMove {
        card,
        from: grouping::NONE.into(),
        to: "priority:high".into(),
        before: None,
        after: None,
    };
    rig.app.update(rig.cx, |app, cx| app.move_card(&moved, cx));
    rig.wait_file("Tareas/Uno.md", "priority: high");
    let text = rig.read("Tareas/Uno.md");
    assert!(
        text.contains("status: todo") && text.contains("order: 1\n"),
        "{text}"
    );
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.start_quick_add("priority:urgent", window, cx);
        let field = app.tasks.quick.as_ref().unwrap().field.clone();
        field.update(cx, |f, cx| f.set_text("Corre", cx));
        app.confirm_quick_add(cx);
    });
    rig.wait_file("Tareas/Corre.md", "priority: urgent");
    assert!(rig.read("Tareas/Corre.md").contains("status: todo"));
}

#[gpui::test]
fn reset_restores_the_factory_board_without_touching_tasks(cx: &mut TestAppContext) {
    let board = "---\ntype: board\ntitle: Mío\ncolumns: [todo=Uno]\nproject: personal\n\
                 group-by: tag\ncard-density: compact\nempty-columns: hide\non-finish: done\n\
                 x-mine: se queda\n---\n";
    let mut files = two_tasks();
    files.push(("Tareas/Tablero.md", board.to_string()));
    let mut rig = open(cx, &files);
    rig.board();
    let before = rig.read("Tareas/Uno.md");
    rig.app.update_in(rig.cx, |app, window, cx| {
        app.open_board_settings(window, cx);
        app.reset_board_form(cx);
        app.save_board_settings(cx);
    });
    until(&rig.app, rig.cx, |app| app.tasks.form.is_none());
    let text = rig.read("Tareas/Tablero.md");
    for gone in [
        "group-by",
        "card-density",
        "empty-columns",
        "on-finish: done",
    ] {
        assert!(!text.contains(gone), "{gone} in {text}");
    }
    assert!(
        text.contains("title: Mío") && text.contains("x-mine: se queda"),
        "{text}"
    );
    assert!(
        text.contains("todo=Por hacer") && text.contains("done=Hecha"),
        "{text}"
    );
    assert_eq!(rig.read("Tareas/Uno.md"), before);
}

#[gpui::test]
fn a_hidden_empty_column_can_still_receive_a_card(cx: &mut TestAppContext) {
    let board = "---\ntype: board\nproject: personal\nempty-columns: hide\n---\n";
    let mut files = two_tasks();
    files.push(("Tareas/Tablero.md", board.to_string()));
    let mut rig = open(cx, &files);
    rig.board();
    let card = rig.card("Uno");
    // Draws the card's "Mover a…" menu open.
    let menu = format!("move-{card}");
    rig.app
        .update(rig.cx, |app, cx| app.toggle_task_menu(&menu, cx));
    rig.cx.run_until_parked();
    let moved = KanbanMove {
        card,
        from: "todo".into(),
        to: "review".into(),
        before: None,
        after: None,
    };
    rig.app.update(rig.cx, |app, cx| app.move_card(&moved, cx));
    rig.wait_file("Tareas/Uno.md", "status: review");
}

/// Column ids with their card ids, as the board would draw them.
type Shape = Vec<(String, Vec<String>)>;

fn shape(app: &QuetzalApp) -> Shape {
    let layout = &app.tasks.layout;
    layout
        .columns
        .iter()
        .map(|c| {
            let cards = c.cards.iter().map(|&i| layout.card_ids[i].to_string());
            (c.id.clone(), cards.collect())
        })
        .collect()
}

#[gpui::test]
fn a_move_is_drawn_at_once_and_never_moves_again(cx: &mut TestAppContext) {
    let files = vec![
        (
            "Tareas/Uno.md",
            task_text(1, "todo", "priority: low\ntags: [a]\n"),
        ),
        (
            "Tareas/Dos.md",
            task_text(2, "done", "priority: high\ntags: [b]\nplan: \"[[P]]\"\n"),
        ),
    ];
    let mut rig = open(cx, &files);
    rig.board();
    let cases = [
        (GroupBy::Status, "todo", "done", "status: done"),
        (
            GroupBy::Priority,
            "priority:low",
            "priority:high",
            "priority: high",
        ),
        (GroupBy::Plan, "__sin", "plan:p", "[[P]]"),
        (GroupBy::Tag, "tag:a", "tag:b", "tags: [b]"),
    ];
    let card = rig.card("Uno");
    for (group, from, to, written) in cases {
        rig.app
            .update(rig.cx, |app, cx| app.set_group_by(group, cx));
        until(&rig.app, rig.cx, |app| app.tasks.board_draft.is_none());
        settle(&mut rig);
        let seen: Rc<RefCell<Vec<Shape>>> = Rc::default();
        let moved = KanbanMove {
            card: card.clone(),
            from: from.into(),
            to: to.into(),
            before: None,
            after: None,
        };
        let record = seen.clone();
        let watch = rig.cx.update(|_, cx| {
            cx.observe(&rig.app, move |app, cx| {
                record.borrow_mut().push(shape(app.read(cx)));
            })
        });
        let now = rig.app.update(rig.cx, |app, cx| {
            app.move_card(&moved, cx);
            shape(app)
        });
        // In the same update as the drop.
        let lands = now.iter().find(|c| c.0 == to).unwrap();
        assert!(lands.1.contains(&card.to_string()), "{group:?}: {now:?}");
        rig.wait_file("Tareas/Uno.md", written);
        settle(&mut rig);
        drop(watch);
        assert!(!seen.borrow().is_empty());
        for later in seen.borrow().iter() {
            assert_eq!(later, &now, "{group:?}");
        }
    }
}

/// Lets the write answer, the index catch up and the reload land.
fn settle(rig: &mut Rig) {
    for _ in 0..30 {
        rig.cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn bounds(rig: &mut Rig, selector: String) -> Bounds<Pixels> {
    rig.cx
        .debug_bounds(Box::leak(selector.into_boxed_str()))
        .unwrap()
}

fn drag(rig: &mut Rig, from: Point<Pixels>, to: Point<Pixels>) {
    let held = Modifiers::none();
    rig.cx.simulate_mouse_down(from, MouseButton::Left, held);
    rig.cx.run_until_parked();
    for _ in 0..3 {
        rig.cx
            .simulate_mouse_move(to, Some(MouseButton::Left), held);
        rig.cx.run_until_parked();
    }
    rig.cx.simulate_mouse_up(to, MouseButton::Left, held);
    rig.cx.run_until_parked();
}

#[gpui::test]
fn pressing_a_cards_controls_does_not_drag_it(cx: &mut TestAppContext) {
    let board = "---\ntype: board\nproject: personal\nempty-columns: hide\n---\n";
    let mut files = two_tasks();
    files.push(("Tareas/Tablero.md", board.to_string()));
    let mut rig = open(cx, &files);
    rig.board();
    rig.cx.run_until_parked();
    let card = rig.card("Uno");
    let on = bounds(&mut rig, format!("board-personal-status-card-{card}"));
    let done = bounds(&mut rig, "board-personal-status-column-done".into()).center();
    let status = |rig: &mut Rig| rig.item("Uno").unwrap().task.status;
    // The "⋯" at the top right of the card.
    let more = point(on.right() - px(22.0), on.top() + px(22.0));

    drag(&mut rig, more, done);
    assert_eq!(status(&mut rig), "todo");
    rig.cx.simulate_click(more, Modifiers::none());
    rig.cx.run_until_parked();
    let menu = format!("move-{card}");
    rig.app.read_with(rig.cx, |app, _| {
        assert!(app.tasks.menu.as_ref().is_some_and(|m| m == &menu));
        assert!(app.tasks.detail.is_none(), "the card opened");
    });
    let panel = bounds(&mut rig, "menu-panel".into());
    // Its padding: no entry is chosen.
    let inside = point(panel.center().x, panel.top() + px(3.0));
    drag(&mut rig, inside, done);
    assert_eq!(status(&mut rig), "todo");

    // The same gesture on the card itself does move it.
    rig.app.update(rig.cx, |app, cx| app.close_task_menu(cx));
    rig.cx.run_until_parked();
    drag(
        &mut rig,
        point(on.left() + px(30.0), on.top() + px(22.0)),
        done,
    );
    assert_eq!(status(&mut rig), "done");
}
