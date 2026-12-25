#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use quetzal_vault::{BoardOutcome, Card, CardKind, LinkTarget, Root, RootKind, Vault};

fn linked(link: &str, title: &str) -> String {
    format!(
        r#"{{"id":"c","type":"rectangle","x":0,"y":0,"width":200,"height":60,"link":"{link}",
"customData":{{"quetzal":{{"card":1,"kind":"board"}}}},"boundElements":[{{"id":"ct","type":"text"}}]}},
{{"id":"ct","type":"text","x":0,"y":0,"width":180,"height":25,"containerId":"c",
"text":"{title}","originalText":"{title}","fontSize":20}}"#
    )
}

fn board(elements: &str) -> String {
    format!(r#"{{"type":"excalidraw","version":2,"elements":[{elements}]}}"#)
}

fn status(v: &Vault, link: &str) -> String {
    match v.card(link, None) {
        Card::Found(info) => info.status.unwrap(),
        Card::Missing => panic!("missing"),
    }
}

#[test]
fn a_task_card_uses_the_columns_of_its_board() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path().join("vault");
    let notes = d.path().join("demo/.selachi/notes");
    let task = |id: &str| format!("---\ntype: task\nid: {id}\nstatus: esperando\n---\n");
    write(&r, "Tareas/Mia.md", &task("t-000001"));
    write(&notes, "tareas/Suya.md", &task("t-000002"));
    write(
        &r,
        "Tareas/Tablero.md",
        "---\ntype: board\ncolumns: [esperando=Esperando respuesta, done=Hecha]\n---\n",
    );
    write(
        &notes,
        "tareas/Tablero.md",
        "---\ntype: board\ncolumns: [esperando=En pausa]\n---\n",
    );
    let v = Vault::open(vec![
        Root::new(&r, RootKind::Vault),
        Root::new(
            &notes,
            RootKind::SelachiProject {
                name: "demo".into(),
            },
        ),
    ])
    .unwrap();
    assert_eq!(status(&v, "quetzal://task/t-000001"), "Esperando respuesta");
    assert_eq!(status(&v, "quetzal://task/t-000002"), "En pausa");
    let both = v.cards(
        &[
            "quetzal://task/t-000001".into(),
            "quetzal://note/No.md".into(),
        ],
        None,
    );
    assert!(
        matches!(&both[0], Card::Found(i) if i.status.as_deref() == Some("Esperando respuesta"))
    );
    assert_eq!(both[1], Card::Missing);
}

#[test]
fn links_of_a_board_its_link_in_a_project_and_the_revision() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path().join("vault");
    let notes = d.path().join("demo/.selachi/notes");
    write(&r, "Idea.md", "x");
    write(&notes, "Idea.md", "del proyecto");
    write(
        &r,
        "Pizarras/Mapa.excalidraw",
        &board(&linked("[[Idea]]", "Idea")),
    );
    write(&notes, "pizarras/Mapa.excalidraw", &board(""));
    let mut v = Vault::open(vec![
        Root::new(&r, RootKind::Vault),
        Root::new(
            &notes,
            RootKind::SelachiProject {
                name: "demo".into(),
            },
        ),
    ])
    .unwrap();
    let path = "pizarras/Mapa.excalidraw";
    assert_eq!(v.board_in(path, Some("demo")).unwrap().root, 1);
    assert_eq!(v.board_in(path, None).unwrap().root, 0);
    assert_eq!(v.board_in("Mapa", Some("demo")).unwrap().root, 1);
    assert!(v.board_in("No", None).is_none());
    assert_eq!(v.root_of(&notes.join("pizarras/Otra.excalidraw")), Some(1));
    let mapa = v.board_in(path, None).unwrap().id.clone();
    let links = v.board_links(&mapa);
    assert_eq!(links.len(), 1);
    assert!(matches!(&links[0].1, LinkTarget::Note(_)));
    // Both roots have `Idea.md`: the link written has to reach the one asked for.
    for note in v.notes().map(|n| n.id.clone()).collect::<Vec<_>>() {
        let link = v
            .card_link_from(&note, Some(v.get(&note).unwrap().root))
            .unwrap();
        let root = v.get(&note).unwrap().root;
        assert_eq!(v.board_links_target(&link, root), LinkTarget::Note(note));
    }
    let before = v.revision();
    v.apply_changes(&[r.join("Idea.md")]);
    assert_eq!(v.revision(), before, "nothing changed");
    write(&r, "Idea.md", "---\ntitle: Otra\n---\n");
    v.apply_changes(&[r.join("Idea.md")]);
    assert!(v.revision() > before);
}

#[test]
fn renaming_a_board_rewrites_the_links_to_it() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    write(r, "Pizarras/Mapa.excalidraw", &board(""));
    write(
        r,
        "Nota.md",
        "[[Mapa]] ![[Mapa.excalidraw]] [b](quetzal://canvas/Pizarras/Mapa.excalidraw) Mapa\n",
    );
    write(
        r,
        "Otra.excalidraw",
        &board(&linked("quetzal://canvas/Pizarras/Mapa.excalidraw", "Mapa")),
    );
    let mut v = vault(r);
    let from = r.join("Pizarras/Mapa.excalidraw");
    let to = r.join("Pizarras/Plan B.excalidraw");
    let linking = v.links_to_board(&from);
    std::fs::rename(&from, &to).unwrap();
    let done = v.follow_board_rename(linking, &to);
    assert_eq!((done.updated, done.left), (1, 0));
    assert_eq!(
        read(r, "Nota.md"),
        "[[Plan B]] ![[Plan B.excalidraw]] [b](quetzal://canvas/Pizarras/Plan%20B.excalidraw) Mapa\n"
    );
    let rewrite = done.boards.unwrap();
    assert_eq!(rewrite.rewrite(&rewrite.boards[0]), BoardOutcome::Rewritten);
    let out = read(r, "Otra.excalidraw");
    assert!(out.contains("canvas/Pizarras/Plan%20B.excalidraw"));
    assert!(out.contains("\"originalText\": \"Plan B\""));
    v.apply_changes(&[r.join("Otra.excalidraw")]);
    let Card::Found(info) = v.card("quetzal://canvas/Pizarras/Plan%20B.excalidraw", None) else {
        panic!("missing");
    };
    assert_eq!(
        (info.kind, info.title.as_str()),
        (CardKind::Board, "Plan B")
    );
}
