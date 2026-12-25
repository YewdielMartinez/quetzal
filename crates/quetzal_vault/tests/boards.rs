#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::fs;
use std::time::{Duration, Instant};

use common::*;
use quetzal_graph::{Filter, NodeKind};
use quetzal_vault::{
    BoardOutcome, Card, CardKind, LinkTarget, Root, RootKind, Vault, VaultWatcher,
};

/// A rectangle card with its bound text, as the module docs of `boards` define it.
fn card(id: &str, link: &str, title: &str) -> String {
    format!(
        r#"{{"id":"{id}","type":"rectangle","x":0,"y":0,"width":200,"height":60,"link":"{link}",
"customData":{{"quetzal":{{"card":1,"kind":"note"}},"other":7}},
"boundElements":[{{"id":"{id}t","type":"text"}}]}},
{{"id":"{id}t","type":"text","x":10,"y":10,"width":180,"height":25,"containerId":"{id}",
"text":"{title}","originalText":"{title}","fontSize":20}}"#
    )
}

fn text(id: &str, value: &str) -> String {
    format!(
        r#"{{"id":"{id}","type":"text","x":0,"y":100,"width":100,"height":25,"text":"{value}","originalText":"{value}"}}"#
    )
}

fn board(elements: &[String]) -> String {
    format!(
        r#"{{"type":"excalidraw","version":2,"elements":[{}],"files":{{"f":{{"dataURL":"data:image/png;base64,SECRETBASE64}}\"]["}}}}}}"#,
        elements.join(",")
    )
}

fn names(boards: Vec<&quetzal_vault::BoardRecord>) -> Vec<&str> {
    boards.iter().map(|b| b.title()).collect()
}

#[test]
fn boards_are_indexed_and_searched_name_first() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    write(r, "Pizarras/Mapa.excalidraw", &board(&[text("a", "cosas")]));
    write(
        r,
        "otro/Plano.excalidraw",
        &board(&[text("a", "el mapa mental")]),
    );
    write(
        r,
        "Roto.excalidraw",
        "{\"elements\":[{\"type\":\"text\",\"text\":\"mapa\"",
    );
    write(r, "Pizarras/.eco_canvas.lock", "");
    let v = vault(r);
    assert_eq!(v.boards().count(), 3);
    assert_eq!(v.notes().count(), 0);
    assert_eq!(names(v.search_boards("mapa", 10)), ["Mapa", "Plano"]);
    assert_eq!(names(v.search_boards("roto", 10)), ["Roto"]);
    assert!(v.search_boards("SECRETBASE64", 10).is_empty());
    let broken = v.search_boards("roto", 1)[0];
    assert!(broken.damaged && broken.text().is_empty() && broken.links.is_empty());
}

#[test]
fn links_backlinks_and_precedence() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    write(r, "Idea.md", "x");
    write(r, "Casa.md", "nota");
    write(r, "Pizarras/Casa.excalidraw", &board(&[]));
    write(
        r,
        "Hacer.md",
        "---\ntype: task\nid: t-abc123\nstatus: todo\n---\n",
    );
    write(
        r,
        "Pizarras/Mapa.excalidraw",
        &board(&[
            card("c", "quetzal://note/Idea.md", "Idea"),
            card("k", "quetzal://task/t-abc123", "Hacer"),
            text("x", "ver [[Casa]] y [[Casa.excalidraw]]"),
            text("y", "[[Mapa2]]"),
        ]),
    );
    write(
        r,
        "Desde.md",
        "[[Casa]] [[Casa.excalidraw]] [b](quetzal://canvas/Pizarras/Mapa)",
    );
    let v = vault(r);
    let (idea, casa, task) = (id(&v, "Idea"), id(&v, "Casa"), id(&v, "Hacer"));
    assert_eq!(names(v.boards_linking(&idea)), ["Mapa"]);
    assert_eq!(names(v.boards_linking(&casa)), ["Mapa"]);
    assert_eq!(names(v.boards_linking(&task)), ["Mapa"]);

    // The note wins for the bare name; with the extension it is the board.
    assert_eq!(v.resolve_link("Casa"), Some(casa.clone()));
    assert_eq!(v.resolve_link("Casa.excalidraw"), None);
    let from = id(&v, "Desde");
    let targets: Vec<LinkTarget> = v.links_of(&from).into_iter().map(|l| l.target).collect();
    assert_eq!(targets[0], LinkTarget::Note(casa));
    assert!(matches!(&targets[1], LinkTarget::File(p) if p.ends_with("Casa.excalidraw")));
    assert!(matches!(&targets[2], LinkTarget::File(p) if p.ends_with("Mapa.excalidraw")));

    let mapa = v.resolve_board("Mapa", None).unwrap().id.clone();
    let casa_board = v.resolve_board("[[Casa]]", None).unwrap().id.clone();
    assert_eq!(v.board_linked_from(&mapa)[0].from, from);
    assert_eq!(v.board_linked_from(&casa_board).len(), 1);
    assert_eq!(names(v.boards_linking_board(&casa_board)), ["Mapa"]);
    assert_eq!(
        v.board_link(&mapa).unwrap(),
        "quetzal://canvas/Pizarras/Mapa.excalidraw"
    );

    // Live cards.
    let Card::Found(info) = v.card(&v.card_link(&task).unwrap(), None) else {
        panic!("no task card");
    };
    assert_eq!((info.kind, info.title.as_str()), (CardKind::Task, "Hacer"));
    assert!(info.status.is_some());
    let Card::Found(info) = v.card("quetzal://canvas/Pizarras/Mapa.excalidraw", None) else {
        panic!("no board card");
    };
    assert_eq!((info.kind, info.title.as_str()), (CardKind::Board, "Mapa"));
    assert_eq!(v.card("quetzal://note/No.md", None), Card::Missing);
}

#[test]
fn boards_are_graph_nodes_when_asked() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    write(r, "Idea.md", "[[Mapa]]");
    write(
        r,
        "Mapa.excalidraw",
        &board(&[
            card("c", "quetzal://note/Idea.md", "Idea"),
            card("d", "dronte://table/c/db/t", "t"),
        ]),
    );
    write(r, "Indice.md", "![[Mapa.excalidraw]]");
    let v = vault(r);
    assert!(v
        .to_graph(&Filter::default())
        .nodes()
        .iter()
        .all(|n| !n.is_board()));
    let g = v.to_graph_with_boards(&Filter::default());
    let at = g.nodes().iter().position(|n| n.is_board()).unwrap();
    assert_eq!(g.nodes()[at].label, "Mapa");
    assert_eq!(g.nodes()[at].kind, NodeKind::Board);
    // Boards and notes are switched off on their own.
    let only = |kind| {
        let filter = Filter {
            kinds: [kind].into(),
            ..Filter::default()
        };
        let g = v.to_graph_with_boards(&filter);
        g.nodes().iter().map(|n| n.is_board()).collect::<Vec<_>>()
    };
    assert_eq!(only(NodeKind::Board), [true]);
    assert_eq!(only(NodeKind::Note), [false, false]);
    assert_eq!(v.board_of_node(&g.nodes()[at].id).unwrap().title(), "Mapa");
    // Idea, Indice and the table; the board is not drawn twice as an attachment.
    assert_eq!(g.neighbors(at).len(), 3);
    assert_eq!(g.nodes().len(), 4);
}

#[test]
fn the_watcher_follows_boards() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    fs::create_dir_all(r.join("Pizarras")).unwrap();
    let mut watcher = VaultWatcher::new(&[Root::new(r, RootKind::Vault)]).unwrap();
    let mut v = vault(r);
    let mut until = |v: &mut Vault, done: &dyn Fn(&Vault) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done(v) {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "timed out");
            if let Some(batch) = watcher.next_batch_timeout(left) {
                v.apply(&batch);
            }
        }
    };
    let found = |v: &Vault, q: &str| !v.search_boards(q, 1).is_empty();
    write(r, "Pizarras/Uno.excalidraw", &board(&[text("a", "alfa")]));
    until(&mut v, &|v| found(v, "alfa"));
    write(r, "Pizarras/Uno.excalidraw", &board(&[text("a", "beta")]));
    until(&mut v, &|v| found(v, "beta") && !found(v, "alfa"));
    fs::rename(
        r.join("Pizarras/Uno.excalidraw"),
        r.join("Pizarras/Dos.excalidraw"),
    )
    .unwrap();
    until(&mut v, &|v| found(v, "Dos") && !found(v, "Uno"));
    fs::remove_file(r.join("Pizarras/Dos.excalidraw")).unwrap();
    until(&mut v, &|v| v.boards().count() == 0);
}

#[test]
fn renaming_a_note_rewrites_boards_on_request() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    write(r, "Idea.md", "x");
    let elements = [
        card("c", "quetzal://note/Idea.md", "Idea"),
        card("m", "quetzal://note/Idea.md", "mi titulo"),
        text("x", "ver [[Idea|esto]] y Idea"),
        card("w", "[[Idea]]", "Idea"),
    ];
    write(r, "Mapa.excalidraw", &board(&elements));
    write(r, "Nada.excalidraw", &board(&[text("x", "Idea")]));
    let mut v = vault(r);
    let renamed = v.rename(&id(&v, "Idea"), "Plan B").unwrap();
    let pending = renamed.boards.unwrap();
    assert_eq!(pending.boards, [r.join("Mapa.excalidraw")]);
    assert!(read(r, "Mapa.excalidraw").contains("quetzal://note/Idea.md"));

    assert_eq!(pending.rewrite(&pending.boards[0]), BoardOutcome::Rewritten);
    let out = read(r, "Mapa.excalidraw");
    assert!(out.contains("quetzal://note/Plan%20B.md") && !out.contains("note/Idea"));
    assert!(out.contains("ver [[Plan B|esto]] y Idea") && out.contains("\"[[Plan B]]\""));
    assert!(out.contains("\"mi titulo\"") && !out.contains("\"originalText\": \"Idea\""));
    assert!(out.contains("SECRETBASE64") && out.contains("\"other\": 7"));
    assert_eq!(pending.rewrite(&pending.boards[0]), BoardOutcome::Unchanged);
    v.apply_changes(&[r.join("Mapa.excalidraw")]);
    assert_eq!(names(v.boards_linking(&renamed.id)), ["Mapa"]);
}

#[test]
fn a_card_link_naming_its_project_resolves_there() {
    let d = tempfile::tempdir().unwrap();
    let (main, demo) = (d.path().join("vault"), d.path().join("demo"));
    write(&main, "Idea.md", "de la boveda");
    write(&demo, "Idea.md", "del proyecto");
    write(&demo, "pizarras/Mapa.excalidraw", &board(&[]));
    let v = Vault::open(vec![
        Root::new(&main, RootKind::Vault),
        Root::new(
            &demo,
            RootKind::SelachiProject {
                name: "Mi web".into(),
            },
        ),
    ])
    .unwrap();
    let found = |link: &str| match v.card(link, Some(0)) {
        Card::Found(info) => match info.target {
            LinkTarget::Note(id) => v.get(&id).unwrap().path().to_path_buf(),
            LinkTarget::File(path) => path,
            other => panic!("{other:?}"),
        },
        Card::Missing => panic!("{link}"),
    };
    let note = "quetzal://note/Idea.md";
    assert_eq!(found(note), main.join("Idea.md"));
    assert_eq!(
        found(&format!("{note}?project=Mi%20web")),
        demo.join("Idea.md")
    );
    // A project that is not mounted: as if it said nothing.
    assert_eq!(found(&format!("{note}?project=otro")), main.join("Idea.md"));
    let canvas = "quetzal://canvas/pizarras/Mapa.excalidraw?project=Mi%20web";
    assert_eq!(found(canvas), demo.join("pizarras/Mapa.excalidraw"));
}
