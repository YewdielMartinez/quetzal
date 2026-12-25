#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::time::Instant;

use common::*;
use quetzal_graph::Filter;

/// `cargo test -p quetzal_vault --release --test perf -- --ignored --nocapture`
#[test]
#[ignore = "timing printout"]
fn scan_2000_notes() {
    let d = tempfile::tempdir().unwrap();
    let filler = "lorem ipsum dolor sit amet, consectetur adipiscing elit. ".repeat(30);
    for i in 0..2000 {
        write(
            d.path(),
            &format!("f{}/Note {i}.md", i % 20),
            &format!(
                "---\nproject: p{}\n---\n#t{} [[Note {}]] [[Note {}]]\n{filler}",
                i % 5,
                i % 30,
                (i + 1) % 2000,
                (i + 7) % 2000
            ),
        );
    }
    let t = Instant::now();
    let v = vault(d.path());
    println!("open: {:?}", t.elapsed());
    let note = id(&v, "Note 10");
    let t = Instant::now();
    assert_eq!(v.backlinks(&note).len(), 2);
    println!("backlinks: {:?}", t.elapsed());
    let t = Instant::now();
    v.unlinked_mentions(&note);
    println!("unlinked_mentions: {:?}", t.elapsed());
    let t = Instant::now();
    v.search("adipiscing 1999", 20);
    println!("search: {:?}", t.elapsed());
    let t = Instant::now();
    let g = v.to_graph(&Filter::default());
    println!("to_graph ({} nodes): {:?}", g.nodes().len(), t.elapsed());
    let mut v = v;
    let t = Instant::now();
    v.apply_changes(&[d.path().join("f0/Note 0.md")]);
    println!("apply one file: {:?}", t.elapsed());
}

/// `cargo test -p quetzal_vault --release --test perf -- --ignored --nocapture boards`
#[test]
#[ignore = "timing printout"]
fn boards() {
    let element = |i: usize| {
        format!(
            r##"{{"id":"e{i}","type":"text","x":{i},"y":0,"width":100,"height":25,"angle":0,
"strokeColor":"#1e1e1e","backgroundColor":"transparent","fillStyle":"solid","strokeWidth":2,
"groupIds":[],"seed":{i},"version":1,"isDeleted":false,"link":null,
"text":"elemento {i} [[Note {i}]]","originalText":"elemento {i} [[Note {i}]]"}}"##
        )
    };
    let elements = (0..100).map(element).collect::<Vec<_>>().join(",");
    let many = tempfile::tempdir().unwrap();
    for i in 0..500 {
        write(
            many.path(),
            &format!("Pizarras/B {i}.excalidraw"),
            &format!(r#"{{"type":"excalidraw","elements":[{elements}],"files":{{}}}}"#),
        );
    }
    vault(many.path());
    let t = Instant::now();
    let v = vault(many.path());
    println!("open, 500 boards of 100 elements: {:?}", t.elapsed());
    let t = Instant::now();
    v.search_boards("elemento 99", 20);
    println!("search_boards: {:?}", t.elapsed());
    let t = Instant::now();
    v.to_graph_with_boards(&Filter::default());
    println!("graph with boards: {:?}", t.elapsed());
    let mut v = v;
    let t = Instant::now();
    v.resync();
    println!("resync, nothing changed: {:?}", t.elapsed());

    let big = tempfile::tempdir().unwrap();
    let image = "A".repeat(10 * 1024 * 1024);
    let files = (0..4)
        .map(|i| format!(r#""f{i}":{{"dataURL":"data:image/png;base64,{image}"}}"#))
        .collect::<Vec<_>>()
        .join(",");
    write(
        big.path(),
        "Big.excalidraw",
        &format!(r#"{{"type":"excalidraw","elements":[{elements}],"files":{{{files}}}}}"#),
    );
    vault(big.path());
    let t = Instant::now();
    let v = vault(big.path());
    println!("open, one 40 MB board: {:?}", t.elapsed());
    assert!(!v.boards().next().unwrap().damaged);
}

/// `cargo test -p quetzal_vault --release --test perf -- --ignored --nocapture index_6500`
#[test]
#[ignore = "timing printout"]
fn index_6500_files_with_tasks_and_documents() {
    use eco_tasks::{Actor, Board, TaskId, TaskPatch, TaskStore};
    use quetzal_vault::{Root, RootKind, Vault};

    let d = tempfile::tempdir().unwrap();
    let project = d.path().join("project");
    let notes = project.join(".selachi/notes");
    let tasks = notes.join("tareas");
    let filler = "lorem ipsum dolor sit amet, consectetur adipiscing elit. ".repeat(30);
    for i in 0..5000 {
        let text = format!(
            "---\nproject: p{}\n---\n#t{} [[Note {}]] [[Task {}]]\n{filler}",
            i % 5,
            i % 30,
            (i + 1) % 5000,
            i % 1000
        );
        write(
            &d.path().join("vault"),
            &format!("f{}/Note {i}.md", i % 20),
            &text,
        );
    }
    for i in 0..1000 {
        let text = format!(
            "---\ntype: task\nid: t-{i:06}\nstatus: todo\norder: {i}\nblocked-by: [\"[[Task {}]]\"]\n---\n{filler}\n",
            (i + 1) % 1000
        );
        write(&tasks, &format!("Task {i}.md"), &text);
    }
    for i in 0..500 {
        let text = format!("# Doc {i}\nver [[Task {}]]\n{filler}\n", i % 1000);
        write(&project, &format!("docs/d{}/Doc {i}.md", i % 10), &text);
    }
    let roots = || {
        vec![
            Root::new(d.path().join("vault"), RootKind::Vault),
            Root::new(&notes, RootKind::SelachiProject { name: "p".into() }),
            Root::project_docs(&project, "p", Vec::new()),
        ]
    };
    // The first open also warms the file cache.
    Vault::open(roots()).unwrap();
    let t = Instant::now();
    let mut v = Vault::open(roots()).unwrap();
    println!("open ({} notes): {:?}", v.notes().count(), t.elapsed());

    let changed = d.path().join("vault/f0/Note 0.md");
    write(&d.path().join("vault"), "f0/Note 0.md", "changed");
    let t = Instant::now();
    v.apply_changes(&[changed]);
    println!("apply one note: {:?}", t.elapsed());
    let changed = tasks.join("Task 5.md");
    let text = std::fs::read_to_string(&changed).unwrap() + "more\n";
    std::fs::write(&changed, text).unwrap();
    let t = Instant::now();
    v.apply_changes(&[changed]);
    println!("apply one task: {:?}", t.elapsed());

    let task = id(&v, "Task 10");
    let t = Instant::now();
    let found = v.linked_from(&task).len();
    println!("linked_from after a change ({found}): {:?}", t.elapsed());
    let t = Instant::now();
    v.linked_from(&task);
    println!("linked_from: {:?}", t.elapsed());
    let t = Instant::now();
    v.links_of(&task);
    println!("links_of: {:?}", t.elapsed());
    let t = Instant::now();
    v.search("adipiscing 499", 20);
    println!("search: {:?}", t.elapsed());
    let t = Instant::now();
    v.problems();
    println!("problems: {:?}", t.elapsed());

    let store = TaskStore::open(&tasks);
    let mut times = Vec::new();
    for i in 0..10 {
        let patch = TaskPatch {
            order: Some(f64::from(i) + 0.5),
            ..TaskPatch::default()
        };
        let t = Instant::now();
        store
            .update(
                &TaskId::parse("t-000500").unwrap(),
                patch,
                &Actor::User,
                &Board::default(),
                "2026-12-24T10:00:00Z",
            )
            .unwrap();
        times.push(t.elapsed());
    }
    times.sort();
    println!(
        "eco_tasks update, 1000 tasks: median {:?}, worst {:?}",
        times[5], times[9]
    );
    let t = Instant::now();
    assert_eq!(store.list().tasks.len(), 1000);
    println!("eco_tasks list: {:?}", t.elapsed());
}
