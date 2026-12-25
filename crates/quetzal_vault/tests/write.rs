#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use quetzal_vault::{Root, RootKind, Vault, VaultError};

#[test]
fn create_and_save_preserve_unknown_front_matter() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    let mut v = vault(r);
    let new = v
        .create_note(
            0,
            "dir/New",
            "New",
            &[("type", "memory"), ("x-y", "1")],
            "hi",
        )
        .unwrap();
    assert_eq!(read(r, "dir/New.md"), "---\ntype: memory\nx-y: 1\n---\nhi");
    v.save(&new, "changed [[Other]]").unwrap();
    assert_eq!(
        read(r, "dir/New.md"),
        "---\ntype: memory\nx-y: 1\n---\nchanged [[Other]]"
    );
    assert_eq!(v.get(&new).unwrap().links, ["Other"]);

    let titled = v
        .create_note(0, "slug.md", "Pretty: name", &[], "")
        .unwrap();
    assert_eq!(v.get(&titled).unwrap().title(), "Pretty: name");

    assert!(matches!(
        v.create_note(0, "dir/New.md", "New", &[], ""),
        Err(VaultError::Exists(_))
    ));
    for bad in [
        "../x",
        "C:/x",
        "a/../../x",
        "target/x",
        ".git/x",
        "CON",
        "a?b",
    ] {
        assert!(v.create_note(0, bad, "x", &[], "").is_err(), "{bad}");
    }
    assert!(v.create_note(0, "k", "k", &[("a\nb", "1")], "").is_err());
    assert_eq!(std::fs::read_dir(r.join("dir")).unwrap().count(), 1);
}

#[test]
fn save_keeps_block_lists_crlf_bom_and_a_leading_rule() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    let front = "\u{feff}---\r\ntags:\r\n  - a\r\n# comment\r\n---\r\n";
    write(r, "A.md", &format!("{front}old"));
    write(r, "B.md", "plain");
    let mut v = vault(r);
    let a = id(&v, "A");
    v.save(&a, "new").unwrap();
    assert_eq!(read(r, "A.md"), format!("{front}new"));
    let b = id(&v, "B");
    v.save(&b, "---\nrule").unwrap();
    assert_eq!(v.get(&b).unwrap().body(), "---\nrule");
}

#[test]
fn rename_rewrites_links_in_other_notes() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    write(r, "Old.md", "self [[Old]]");
    write(
        r,
        "Ref.md",
        "[[old]] [[Old|alias]] ![[Old#h]] [[Old.md]] `[[Old]]` [[Older]]",
    );
    write(r, "Older.md", "x");
    let mut v = vault(r);
    let out = v.rename(&id(&v, "Old"), "Fresh").unwrap();
    assert_eq!(
        read(r, "Ref.md"),
        "[[Fresh]] [[Fresh|alias]] ![[Fresh#h]] [[Fresh.md]] `[[Old]]` [[Older]]"
    );
    assert_eq!(read(r, "Fresh.md"), "self [[Fresh]]");
    assert!(!r.join("Old.md").exists());
    assert_eq!(v.get(&out.id).unwrap().title(), "Fresh");
    assert_eq!(out.updated.len(), 2);
    assert_eq!(titles(v.backlinks(&out.id)), ["Ref"]);

    // Case-only rename, and refusing a taken or unlinkable name.
    let out = v.rename(&out.id, "fresh").unwrap();
    assert_eq!(v.get(&out.id).unwrap().title(), "fresh");
    assert!(matches!(
        v.rename(&out.id, "older"),
        Err(VaultError::Exists(_))
    ));
    assert!(matches!(
        v.rename(&out.id, "a[b]"),
        Err(VaultError::InvalidName)
    ));
}

#[test]
fn rename_qualifies_the_link_when_the_new_name_is_ambiguous() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    write(r, "Same.md", "x");
    write(r, "deep/dir/Old.md", "x");
    write(r, "Ref.md", "[[Old]]");
    let mut v = vault(r);
    let out = v.rename(&id(&v, "Old"), "Same").unwrap();
    assert_eq!(read(r, "Ref.md"), "[[deep/dir/Same]]");
    assert_eq!(titles(v.backlinks(&out.id)), ["Ref"]);
}

#[test]
fn read_only_roots_refuse_every_write() {
    let rw = tempfile::tempdir().unwrap();
    let ro = tempfile::tempdir().unwrap();
    write(rw.path(), "T.md", "x");
    write(ro.path(), "Locked.md", "[[T]]");
    let mut v = Vault::open(vec![
        Root::new(rw.path(), RootKind::Vault),
        Root::new(ro.path(), RootKind::Manual).read_only(),
    ])
    .unwrap();
    let locked = id(&v, "Locked");
    let is_ro = |e: VaultError| matches!(e, VaultError::ReadOnly(_));
    assert!(is_ro(v.save(&locked, "y").unwrap_err()));
    assert!(is_ro(v.delete(&locked).unwrap_err()));
    assert!(is_ro(v.rename(&locked, "Z").unwrap_err()));
    assert!(is_ro(v.create_note(1, "n", "n", &[], "").unwrap_err()));

    let out = v.rename(&id(&v, "T"), "U").unwrap();
    assert_eq!(out.skipped_read_only, [locked]);
    assert_eq!(read(ro.path(), "Locked.md"), "[[T]]");
}

#[test]
fn delete_removes_file_and_index_entry() {
    let d = tempfile::tempdir().unwrap();
    write(d.path(), "A.md", "x");
    let mut v = vault(d.path());
    let a = id(&v, "A");
    v.delete(&a).unwrap();
    assert!(v.get(&a).is_none());
    assert!(!d.path().join("A.md").exists());
    assert!(matches!(v.delete(&a), Err(VaultError::NotFound(_))));
}

#[test]
fn save_does_not_resurrect_a_file_deleted_outside() {
    let d = tempfile::tempdir().unwrap();
    write(d.path(), "A.md", "---\ntype: memory\n---\nx");
    let mut v = vault(d.path());
    let a = id(&v, "A");
    std::fs::remove_file(d.path().join("A.md")).unwrap();
    assert!(matches!(v.save(&a, "y"), Err(VaultError::Io(_))));
    assert!(!d.path().join("A.md").exists());
}
