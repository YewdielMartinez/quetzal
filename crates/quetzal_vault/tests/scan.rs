#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use quetzal_vault::{NoteKind, Root, RootKind, Vault};

#[test]
fn scan_picks_notes_and_attachments_and_skips_build_and_hidden_dirs() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    write(r, "A.md", "a");
    write(r, "sub/B.txt", "b");
    write(r, "img/pic.png", "x");
    write(r, ".selachi/notes/P.md", "p");
    write(r, ".selachi/agents/no.md", "n");
    write(r, ".selachi/loose.md", "n");
    write(r, ".obsidian/no.md", "n");
    write(r, ".git/no.md", "n");
    write(r, "target/no.md", "n");
    write(r, "sub/node_modules/no.md", "n");
    write(r, ".hidden.md", "n");
    write(r, "C.md.tmp", "n");

    let v = vault(r);
    assert_eq!(titles(v.notes()), ["A", "B", "P"]);
    let files: Vec<_> = v.attachments().map(|a| a.rel_path.clone()).collect();
    assert_eq!(files, ["img/pic.png"]);
}

#[test]
fn ids_are_stable_and_nested_or_repeated_roots_do_not_duplicate() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    write(r, "A.md", "a");
    write(r, "proj/.selachi/notes/P.md", "p");
    let roots = || {
        vec![
            Root::new(r, RootKind::Vault),
            Root::new(
                r.join("proj/.selachi/notes"),
                RootKind::SelachiProject {
                    name: "proj".into(),
                },
            ),
            Root::new(r, RootKind::Manual),
            Root::new(r.join("missing"), RootKind::SelachiGlobal),
        ]
    };
    let first = Vault::open(roots()).unwrap();
    let second = Vault::open(roots()).unwrap();
    assert_eq!(first.notes().count(), 2);
    assert_eq!(id(&first, "A"), id(&second, "A"));
    let p = first.get(&id(&first, "P")).unwrap();
    assert_eq!(p.rel_path, "P.md");
    assert_eq!(p.project.as_deref(), Some("proj"));
    assert!(matches!(
        first.roots()[p.root].kind,
        RootKind::SelachiProject { .. }
    ));
}

#[test]
fn front_matter_gives_kind_project_source_and_tags() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    write(
        r,
        "M.md",
        "---\ntype: memory\nproject: Eco\ntags: [a, \"b c\"]\nweird: kept\n---\nbody #inline #1 `#code`\n# Heading\n",
    );
    write(
        r,
        "Y.md",
        "---\ntype: table\ntags:\n  - x\n  - y\nsource: dronte://c/db/t\n---\nbody\n",
    );
    write(
        r,
        "D.md",
        "---\r\nid: 1\r\nkind: note\r\ntarget: dronte://c/db/u?pk=id=1\r\n---\r\nhi\r\n",
    );
    write(r, "plain.md", "---\nnot front matter\n---\n");
    write(
        r,
        "Q.md",
        "\u{feff}---\ntype: query\ntitle: Ventas del mes\n---\nq",
    );
    write(r, "C.md", "---\ntype: chat\n---\n[t](selachi://thread/3)");

    let v = vault(r);
    let m = v.get(&id(&v, "M")).unwrap();
    assert_eq!(m.kind, NoteKind::Memory);
    assert_eq!(m.project.as_deref(), Some("Eco"));
    assert_eq!(m.tags, ["a", "b c", "inline"]);
    assert_eq!(m.front("weird"), Some("kept"));
    assert!(m.body().starts_with("body"));

    let y = v.get(&id(&v, "Y")).unwrap();
    assert_eq!(y.kind, NoteKind::Table);
    assert_eq!(y.tags, ["x", "y"]);
    assert_eq!(y.source.as_deref(), Some("dronte://c/db/t"));
    assert_eq!(y.body(), "body\n");

    let dronte = v.get(&id(&v, "D")).unwrap();
    assert_eq!(dronte.kind, NoteKind::Note);
    assert_eq!(dronte.source.as_deref(), Some("dronte://c/db/u?pk=id=1"));

    let plain = v.get(&id(&v, "plain")).unwrap();
    assert!(plain.body().starts_with("---"));

    let q = v.get(&id(&v, "Ventas del mes")).unwrap();
    assert_eq!(q.kind, NoteKind::Query);

    let c = v.get(&id(&v, "C")).unwrap();
    assert_eq!(c.kind, NoteKind::Chat);
    assert_eq!(c.references, ["selachi://thread/3"]);
}
