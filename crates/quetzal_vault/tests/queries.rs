#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use quetzal_vault::{NoteKind, Root, RootKind, Vault};

#[test]
fn links_resolve_like_obsidian_and_prefer_the_same_root() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    write(a.path(), "Ideas.md", "in a");
    write(a.path(), "dir/Deep.md", "x");
    write(a.path(), "T.md", "---\ntitle: Otro nombre\n---\n");
    write(b.path(), "Ideas.md", "in b");
    write(b.path(), "From.md", "[[ideas]]");
    let v = Vault::open(vec![
        Root::new(a.path(), RootKind::Vault),
        Root::new(b.path(), RootKind::Manual),
    ])
    .unwrap();
    let root_of = |id: &quetzal_vault::NoteId| v.get(id).unwrap().root;

    assert_eq!(root_of(&v.resolve_link("IDEAS").unwrap()), 0);
    let from = id(&v, "From");
    assert_eq!(root_of(&v.resolve_link_from("Ideas.md", &from).unwrap()), 1);
    assert_eq!(v.resolve_link("dir/deep#Part|alias"), Some(id(&v, "Deep")));
    assert_eq!(v.resolve_link("[[Deep]]"), Some(id(&v, "Deep")));
    assert_eq!(v.resolve_link("Otro Nombre"), Some(id(&v, "Otro nombre")));
    assert_eq!(v.resolve_link("t"), Some(id(&v, "Otro nombre")));
    assert_eq!(v.resolve_link("nope"), None);
    assert_eq!(v.resolve_link("other/Deep"), None);
}

#[test]
fn backlinks_ignore_code_and_self() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    write(r, "Target.md", "[[Target]]");
    write(r, "One.md", "see [[target|this]]");
    write(r, "Two.md", "see [[Target#h]]");
    write(r, "Code.md", "`[[Target]]`\n```\n[[Target]]\n```\n");
    let v = vault(r);
    assert_eq!(titles(v.backlinks(&id(&v, "Target"))), ["One", "Two"]);
}

#[test]
fn unlinked_mentions_are_whole_words_outside_links_and_code() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    write(r, "Rust.md", "Rust itself");
    write(r, "A.md", "intro\nI like RUST a lot");
    write(r, "B.md", "[[Rust]] and [rust](http://x/rust) `rust`");
    write(r, "C.md", "rusty trust");
    let v = vault(r);
    let mentions = v.unlinked_mentions(&id(&v, "Rust"));
    assert_eq!(mentions.len(), 1);
    assert_eq!(mentions[0].id, id(&v, "A"));
    assert_eq!(mentions[0].line, 1);
    assert_eq!(mentions[0].text, "I like RUST a lot");
}

#[test]
fn filters_tag_counts_search_and_tasks() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    write(
        r,
        "Alpha.md",
        "---\nproject: Eco\ntype: memory\n---\n#db/sql #x\n- [ ] do it\n",
    );
    write(r, "Beta.md", "---\nproject: eco\n---\n#DB about zebras");
    write(r, "Zebra.md", "nothing");
    let v = vault(r);
    assert_eq!(titles(v.by_tag("db")), ["Alpha", "Beta"]);
    assert_eq!(titles(v.by_tag("#db/sql")), ["Alpha"]);
    assert_eq!(titles(v.by_kind(NoteKind::Memory)), ["Alpha"]);
    assert_eq!(titles(v.by_project("ECO")), ["Alpha", "Beta"]);
    assert_eq!(v.projects(), ["Eco"]);
    let tags = v.tags();
    assert_eq!(tags.len(), 3);
    assert!(tags
        .iter()
        .any(|(t, n)| t.eq_ignore_ascii_case("db") && *n == 1));
    let found = v.search("zebra", 10);
    assert_eq!(found[0].title(), "Zebra");
    assert_eq!(found[1].title(), "Beta");
    assert_eq!(v.search("zebra", 1).len(), 1);
    assert_eq!(v.tasks(&id(&v, "Alpha"))[0].text, "do it");
}
