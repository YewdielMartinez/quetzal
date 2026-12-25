#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::fs;
use std::time::{Duration, Instant};

use common::*;
use quetzal_vault::{Root, RootKind, Vault, VaultWatcher};

/// Applies batches until `done`, blocking on the watcher channel (no sleeps).
fn until(watcher: &mut VaultWatcher, vault: &mut Vault, done: impl Fn(&Vault) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(vault) {
        let left = deadline.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "timed out: {:?}", titles(vault.notes()));
        if let Some(batch) = watcher.next_batch_timeout(left) {
            vault.apply(&batch);
        }
    }
}

fn has(vault: &Vault, title: &str) -> bool {
    vault.notes().any(|n| n.title() == title)
}

#[test]
fn apply_changes_reports_what_changed() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    write(r, "A.md", "a");
    write(r, "sub/B.md", "b");
    let mut v = vault(r);
    let a = id(&v, "A");
    let b = id(&v, "B");

    assert!(v.apply_changes(&[r.join("A.md")]).is_empty());

    write(r, "A.md", "a2");
    write(r, "C.md", "c");
    let set = v.apply_changes(&[r.join("A.md"), r.join("C.md")]);
    assert_eq!(set.updated, std::slice::from_ref(&a));
    assert_eq!(set.added, [id(&v, "C")]);

    fs::remove_dir_all(r.join("sub")).unwrap();
    let set = v.apply_changes(&[r.join("sub")]);
    assert_eq!(set.removed, [b]);

    write(r, "new/deep/D.md", "d");
    write(r, "new/img.png", "x");
    let set = v.apply_changes(&[r.join("new")]);
    assert_eq!(set.added, [id(&v, "D")]);
    assert!(set.attachments_changed);

    // A known directory is only synced one level deep.
    write(r, "E.md", "e");
    fs::remove_file(r.join("A.md")).unwrap();
    let set = v.apply_changes(&[r.to_path_buf()]);
    assert_eq!(set.added, [id(&v, "E")]);
    assert_eq!(set.removed, [a]);

    write(r, "target/x.md", "x");
    assert!(v
        .apply_changes(&[r.join("target/x.md"), r.join("target")])
        .is_empty());

    fs::rename(r.join("E.md"), r.join("e.md")).unwrap();
    v.apply_changes(&[r.join("E.md"), r.join("e.md")]);
    assert!(has(&v, "e") && !has(&v, "E"));
}

#[test]
fn resync_catches_up_after_lost_events() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    write(r, "A.md", "a");
    let mut v = vault(r);
    write(r, "x/y/Z.md", "z");
    fs::remove_file(r.join("A.md")).unwrap();
    let set = v.resync();
    assert_eq!(set.added.len(), 1);
    assert_eq!(set.removed.len(), 1);
    assert!(has(&v, "Z"));
}

#[test]
fn watcher_follows_create_modify_rename_delete() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    let mut v = vault(r);
    let mut w = VaultWatcher::new(v.roots()).unwrap();

    write(r, "A.md", "one");
    until(&mut w, &mut v, |v| has(v, "A"));
    write(r, "A.md", "two");
    until(&mut w, &mut v, |v| v.notes().any(|n| n.body() == "two"));
    fs::rename(r.join("A.md"), r.join("B.md")).unwrap();
    until(&mut w, &mut v, |v| has(v, "B") && !has(v, "A"));
    write(r, "dir/C.md", "c");
    until(&mut w, &mut v, |v| has(v, "C"));
    fs::rename(r.join("dir"), r.join("dir2")).unwrap();
    until(&mut w, &mut v, |v| {
        v.notes().any(|n| n.rel_path == "dir2/C.md") && v.notes().count() == 2
    });
    fs::remove_file(r.join("B.md")).unwrap();
    until(&mut w, &mut v, |v| !has(v, "B"));
}

#[test]
fn watcher_picks_up_a_root_created_later() {
    let d = tempfile::tempdir().unwrap();
    let notes = d.path().join("proj/.selachi/notes");
    fs::create_dir_all(d.path().join("proj")).unwrap();
    let mut v = Vault::open(vec![Root::new(&notes, RootKind::Manual)]).unwrap();
    let mut w = VaultWatcher::new(v.roots()).unwrap();
    write(&notes, "Late.md", "x");
    until(&mut w, &mut v, |v| has(v, "Late"));
    write(&notes, "Later.md", "x");
    until(&mut w, &mut v, |v| has(v, "Later"));
    fs::remove_dir_all(d.path().join("proj/.selachi")).unwrap();
    until(&mut w, &mut v, |v| v.notes().count() == 0);
    write(&notes, "Again.md", "x");
    until(&mut w, &mut v, |v| has(v, "Again"));
}

#[test]
fn stop_handle_unblocks_the_waiting_thread() {
    let d = tempfile::tempdir().unwrap();
    let v = vault(d.path());
    let mut w = VaultWatcher::new(v.roots()).unwrap();
    let stop = w.watch_handle();
    let waiter = std::thread::spawn(move || w.next_batch().is_none());
    stop.stop();
    assert!(waiter.join().unwrap());
}

#[test]
fn watcher_notices_a_hidden_notes_folder_moved_away() {
    let d = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let r = d.path();
    write(r, ".selachi/notes/P.md", "p");
    let mut v = vault(r);
    let mut w = VaultWatcher::new(v.roots()).unwrap();
    fs::rename(r.join(".selachi"), outside.path().join("gone")).unwrap();
    until(&mut w, &mut v, |v| v.notes().count() == 0);
}

#[test]
fn a_folder_replaced_by_a_file_and_back_leaves_no_leftovers() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    write(r, "x.md/inner.md", "i");
    let mut v = vault(r);
    fs::remove_dir_all(r.join("x.md")).unwrap();
    write(r, "x.md", "file");
    v.apply_changes(&[r.join("x.md")]);
    assert_eq!(titles(v.notes()), ["x"]);
    fs::remove_file(r.join("x.md")).unwrap();
    write(r, "x.md/inner.md", "i");
    v.apply_changes(&[r.join("x.md")]);
    assert_eq!(titles(v.notes()), ["inner"]);
}

#[test]
fn a_folder_mounted_later_is_indexed_and_watched() {
    let d = tempfile::tempdir().unwrap();
    let (main, extra) = (d.path().join("main"), d.path().join("app/.selachi/notes"));
    fs::create_dir_all(&main).unwrap();
    write(&extra, "Old.md", "x");
    let roots = vec![Root::new(&main, RootKind::Vault)];
    let mut watcher = VaultWatcher::new(&roots).unwrap();
    let mut v = Vault::open(roots).unwrap();
    let project = Root::new(&extra, RootKind::SelachiProject { name: "app".into() });

    let (added, changes) = v.add_roots(vec![project.clone(), Root::new(&main, RootKind::Manual)]);
    assert_eq!(added, [project]);
    assert_eq!(changes.added, [id(&v, "Old")]);
    assert_eq!(v.roots().len(), 2);
    assert!(v.add_roots(added.clone()).0.is_empty());

    watcher.watch_handle().add_roots(added);
    // The handle only queues; this batch places the watch.
    watcher.next_batch_timeout(Duration::from_secs(5));
    write(&extra, "New.md", "y");
    until(&mut watcher, &mut v, |v| has(v, "New"));
}
