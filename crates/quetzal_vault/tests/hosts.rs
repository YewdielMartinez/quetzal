#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use quetzal_vault::hosts::*;
use quetzal_vault::RootKind;
use rusqlite::Connection;

fn state_db(dir: &Path, projects: &[(&Path, &str, i64)]) -> PathBuf {
    let path = dir.join("state.db");
    let db = Connection::open(&path).unwrap();
    db.pragma_update(None, "journal_mode", "WAL").unwrap();
    db.execute_batch(
        "CREATE TABLE projects(id INTEGER PRIMARY KEY, key TEXT, path TEXT NOT NULL,
         name TEXT NOT NULL, kind TEXT, pinned INTEGER NOT NULL DEFAULT 0, last_opened INTEGER)",
    )
    .unwrap();
    for (p, name, opened) in projects {
        db.execute(
            "INSERT INTO projects(path, name, last_opened) VALUES (?1, ?2, ?3)",
            rusqlite::params![p.to_string_lossy(), name, opened],
        )
        .unwrap();
    }
    path
}

#[test]
fn project_list_is_read_from_selachis_state_db() {
    let d = tempfile::tempdir().unwrap();
    let old = d.path().join("old");
    let new = d.path().join("new");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::create_dir_all(&new).unwrap();
    let gone = d.path().join("gone");
    let db = state_db(
        d.path(),
        &[(&old, "old", 1), (&new, "new", 2), (&gone, "gone", 3)],
    );

    let names: Vec<_> = parse_selachi_projects(&db)
        .unwrap()
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(names, ["gone", "new", "old"]);

    let roots = selachi_project_roots(&db).unwrap();
    assert_eq!(roots.len(), 2);
    assert_eq!(roots[0].path, new.join(".selachi").join("notes"));
    assert_eq!(
        roots[0].kind,
        RootKind::SelachiProject { name: "new".into() }
    );
    assert!(!roots[0].read_only);

    assert!(parse_selachi_projects(&d.path().join("no.db"))
        .unwrap()
        .is_empty());
    assert!(!d.path().join("no.db").exists());
    std::fs::write(d.path().join("bad.db"), "not a database").unwrap();
    assert!(parse_selachi_projects(&d.path().join("bad.db")).is_err());
}

#[test]
fn data_dirs_follow_the_same_rules_as_the_hosts() {
    let v = |s: &str| Some(std::ffi::OsString::from(s));
    assert_eq!(
        selachi_data_dir_from(v("D:/data"), v("C:/roaming")),
        Some(PathBuf::from("D:/data"))
    );
    assert_eq!(
        selachi_data_dir_from(v(""), v("C:/roaming")),
        Some(Path::new("C:/roaming").join("Selachi"))
    );
    assert_eq!(selachi_data_dir_from(None, None), None);
}

#[test]
fn dronte_folder_is_the_saved_preference_or_selachis_global_notes() {
    let d = tempfile::tempdir().unwrap();
    let selachi = d.path().join("selachi");
    let db = d.path().join("dronte.db");
    assert_eq!(dronte_notes_dir(&db, &selachi), selachi.join("notes"));
    assert!(!db.exists());
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(
        "CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT);
         INSERT INTO settings VALUES('notes_dir', ' D:/mine ');",
    )
    .unwrap();
    assert_eq!(dronte_notes_dir(&db, &selachi), PathBuf::from("D:/mine"));
}
