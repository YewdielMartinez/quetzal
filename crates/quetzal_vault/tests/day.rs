#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::fs::File;
use std::time::{Duration, Instant};

use common::*;
use eco_journal::{Day, Places, Span};
use quetzal_vault::{DoneTask, NoteRecord, Root, RootKind, Vault};

fn day(text: &str) -> Day {
    Day::parse_iso(text).unwrap()
}

const TODAY: &str = "2026-12-24";

fn places() -> Places {
    Places {
        folder: "Diario".into(),
        format: "YYYY-MM-DD".into(),
    }
}

/// `minutes` after local midnight of `date`, as a task log writes it (UTC) and as a file time.
fn at(date: &str, minutes: u64) -> (String, std::time::SystemTime) {
    let span = Span::over(day(date), day(date));
    let time = span.since + Duration::from_secs(minutes * 60);
    let hour: u64 = span.start[11..13].parse().unwrap();
    let minute: u64 = span.start[14..].parse().unwrap();
    let total = hour * 60 + minute + minutes;
    let utc = Day::parse_iso(&span.start[..10]).unwrap();
    let utc = if total >= 1440 { utc.next() } else { utc };
    let stamp = format!("{} {:02}:{:02}", utc.iso(), total / 60 % 24, total % 60);
    (stamp, time)
}

fn task(n: u32, status: &str, extra: &str, log: &str) -> String {
    format!("---\ntype: task\nid: t-{n:06}\nstatus: {status}\n{extra}---\n\n## Bitácora\n{log}")
}

fn done(n: u32, date: &str, minutes: u64) -> String {
    let (stamp, _) = at(date, minutes);
    task(
        n,
        "done",
        "",
        &format!("- {stamp} · usuario · Cambió el estado a done\n"),
    )
}

fn touch(dir: &std::path::Path, rel: &str, date: &str, minutes: u64) {
    let file = File::options().write(true).open(dir.join(rel)).unwrap();
    file.set_modified(at(date, minutes).1).unwrap();
}

fn names<'a>(notes: impl IntoIterator<Item = &'a &'a NoteRecord>) -> Vec<&'a str> {
    notes.into_iter().map(|n| n.stem()).collect()
}

fn finished<'a>(tasks: &'a [DoneTask<'a>]) -> Vec<(&'a str, String, &'a str)> {
    tasks
        .iter()
        .map(|t| (t.note.stem(), t.day.iso(), t.time.as_str()))
        .collect()
}

#[test]
fn the_tasks_of_a_day() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    let due = |n, status: &str, date: &str| task(n, status, &format!("due: {date}\n"), "");
    write(dir, "Tareas/Vencida.md", &due(1, "todo", "2026-12-20"));
    write(dir, "Tareas/Hoy.md", &due(2, "in-progress", TODAY));
    write(dir, "Tareas/Luego.md", &due(3, "todo", "2026-12-30"));
    write(dir, "Tareas/Ya.md", &due(4, "done", TODAY));
    write(dir, "Tareas/Revision.md", &task(5, "review", "", ""));
    write(dir, "Tareas/Tarde.md", &done(6, TODAY, 1439));
    write(dir, "Tareas/Temprano.md", &done(7, TODAY, 0));
    write(dir, "Tareas/Ayer.md", &done(8, "2026-12-23", 1439));
    let (stamp, _) = at(TODAY, 60);
    // Finished into review, not done; and done without any entry saying when.
    let review = format!("- {stamp} · a · Terminó: x\n");
    write(dir, "Tareas/Entregada.md", &task(9, "review", "", &review));
    let direct = task(10, "done", "project: demo\n", &review);
    write(dir, "Tareas/Directa.md", &direct);

    let vault = vault(dir);
    let today = vault.day(day(TODAY), day(TODAY), &places());
    assert_eq!(names(&today.overdue), ["Vencida"]);
    assert_eq!(names(&today.due), ["Hoy"]);
    assert_eq!(names(&today.active), ["Entregada", "Hoy", "Revision"]);
    assert_eq!(
        finished(&today.done),
        [
            ("Temprano", TODAY.into(), "00:00"),
            ("Directa", TODAY.into(), "01:00"),
            ("Tarde", TODAY.into(), "23:59"),
        ]
    );

    // Another day: only what was due then, and nothing is "in progress".
    let other = vault.day(day("2026-12-20"), day(TODAY), &places());
    assert_eq!(names(&other.due), ["Vencida"]);
    assert!(other.overdue.is_empty() && other.active.is_empty() && other.done.is_empty());
    let yesterday = vault.day(day("2026-12-23"), day(TODAY), &places());
    assert_eq!(finished(&yesterday.done)[0].0, "Ayer");

    let range = |project| vault.finished_tasks(day("2026-12-23"), day(TODAY), project);
    assert_eq!(range(None).len(), 4);
    assert_eq!(
        finished(&range(Some("Demo"))),
        [("Directa", TODAY.into(), "01:00")]
    );
    assert_eq!(range(Some("personal")).len(), 3);
    assert!(range(Some("otro")).is_empty());
}

#[test]
fn the_notes_and_boards_of_a_day() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path();
    let files = [
        "Nota.md",
        "Borde.md",
        "Antes.md",
        "diario/2026-12-24.md",
        "Diario/Agentes/2026-12-24 (agentes).md",
        "Diario/Suelta.md",
        "Diarios/Fuera.md",
        "Tareas/T.md",
        "Tareas/tablero.md",
    ];
    for rel in files {
        write(dir, rel, "x");
    }
    write(dir, "Tareas/T.md", &task(1, "todo", "", ""));
    write(
        dir,
        "Pizarras/P.excalidraw",
        r#"{"type":"excalidraw","elements":[]}"#,
    );
    for rel in files.iter().chain(&["Pizarras/P.excalidraw"]) {
        touch(dir, rel, TODAY, 600);
    }
    touch(dir, "Borde.md", TODAY, 0);
    touch(dir, "Antes.md", "2026-12-23", 1439);

    let vault = vault(dir);
    let view = vault.day(day(TODAY), day(TODAY), &places());
    // Newest first.
    assert_eq!(names(&view.notes), ["Fuera", "Nota", "Borde"]);
    assert_eq!(view.boards.len(), 1);
    assert_eq!(view.boards[0].title(), "P");

    // A diary at the top of the vault leaves the other notes in.
    let top = Places {
        folder: String::new(),
        ..places()
    };
    write(dir, "2026-12-24.md", "x");
    let vault = common::vault(dir);
    let view = vault.day(Day::new(2026, 12, 24).unwrap(), day(TODAY), &top);
    let paths: Vec<&str> = view.notes.iter().map(|n| n.rel_path.as_str()).collect();
    assert!(!paths.contains(&"2026-12-24.md"));
    assert!(!paths.contains(&"Diario/Agentes/2026-12-24 (agentes).md"));
    // Windows kept the casing of the first file written there.
    assert!(paths.contains(&"diario/Suelta.md"));
}

#[test]
fn the_days_that_have_a_note() {
    let d = tempfile::tempdir().unwrap();
    for rel in [
        "Diario/2026-12-24.md",
        "Diario/2026-01-02.md",
        "Diario/Ideas.md",
        "Diario/Agentes/2026-11-11 (agentes).md",
        "2026-10-10.md",
    ] {
        write(d.path(), rel, "x");
    }
    let other = tempfile::tempdir().unwrap();
    write(other.path(), "Diario/2026-09-09.md", "x");
    let vault = Vault::open(vec![
        Root::new(d.path(), RootKind::Vault),
        Root::new(other.path(), RootKind::Manual),
    ])
    .unwrap();
    let found: Vec<String> = vault
        .days_with_note(&places())
        .into_iter()
        .map(|d| d.iso())
        .collect();
    assert_eq!(found, ["2026-01-02", "2026-12-24"]);
}

/// `cargo test -p quetzal_vault --release --test day -- --ignored --nocapture`
#[test]
#[ignore = "timing printout"]
fn a_day_of_5000_notes_and_1000_tasks() {
    let d = tempfile::tempdir().unwrap();
    for i in 0..5000 {
        let folder = if i % 10 == 0 {
            "Diario".into()
        } else {
            format!("f{}", i % 20)
        };
        write(d.path(), &format!("{folder}/Note {i}.md"), "texto");
    }
    let (stamp, _) = at(TODAY, 600);
    for i in 0..1000 {
        let log: String = (0..10)
            .map(|_| format!("- {stamp} · a · comentario\n"))
            .collect();
        let status = ["todo", "in-progress", "review", "done"][i % 4];
        let text = task(
            i as u32,
            status,
            "due: 2026-12-24\n",
            &format!("- {stamp} · a · Cambió el estado a done\n{log}"),
        );
        write(d.path(), &format!("Tareas/Task {i}.md"), &text);
    }
    for i in 0..5000 {
        let folder = if i % 10 == 0 {
            "Diario".into()
        } else {
            format!("f{}", i % 20)
        };
        touch(d.path(), &format!("{folder}/Note {i}.md"), TODAY, 600);
    }
    let vault = vault(d.path());
    let places = places();
    // Every note was modified that day and every task has something to say: the worst case.
    let now = day(TODAY);
    let mut times = Vec::new();
    let mut size = 0;
    for _ in 0..20 {
        let t = Instant::now();
        let view = vault.day(now, now, &places);
        times.push(t.elapsed());
        size = view.due.len() + view.done.len() + view.active.len() + view.notes.len();
    }
    times.sort();
    println!(
        "day ({size} items): median {:?}, worst {:?}",
        times[10], times[19]
    );
    assert!(times[10] < Duration::from_millis(5));
}
