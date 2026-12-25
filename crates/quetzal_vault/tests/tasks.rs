#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Tasks, plans and boards in the index, and typed links between everything.

mod common;

use std::path::Path;

use common::*;
use quetzal_vault::{LinkKind, LinkTarget, NoteKind, Root, RootKind, TaskId, Vault};

fn task(id: &str, more: &str) -> String {
    format!("---\ntype: task\nid: {id}\nstatus: todo\n{more}---\nCuerpo\n")
}

#[test]
fn task_board_and_plan_kinds_expose_the_task_fields() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(
        p,
        "Tareas/Uno.md",
        &task("t-aaaaaa", "priority: high\ndue: 2026-12-30\ntags: [api]\n"),
    );
    write(p, "Tablero.md", "---\ntype: board\n---\n");
    write(p, "Plan.md", "---\ntype: plan\nstatus: draft\n---\n# P\n");
    let v = vault(p);
    let one = v.get(&id(&v, "Uno")).unwrap();
    assert_eq!(one.kind, NoteKind::Task);
    let fields = one.task().unwrap();
    assert_eq!(fields.id.as_str(), "t-aaaaaa");
    assert_eq!(fields.status, "todo");
    assert_eq!(fields.due.unwrap().to_string(), "2026-12-30");
    assert_eq!(one.tags, ["api"]);
    assert_eq!(v.get(&id(&v, "Tablero")).unwrap().kind, NoteKind::Board);
    assert_eq!(v.get(&id(&v, "Plan")).unwrap().kind, NoteKind::Plan);
    assert!(v.problems().is_empty());
    let found = v.task_by_id(&TaskId::parse("t-aaaaaa").unwrap()).unwrap();
    assert_eq!(found.title(), "Uno");
}

#[test]
fn broken_front_matter_and_repeated_ids_are_problems_and_nothing_is_rewritten() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let broken = "---\ntype: task\nid: t-aaaaaa\ntags:\n  - a\n---\n";
    write(p, "Tareas/Rota.md", broken);
    write(p, "Tareas/SinId.md", "---\ntype: task\n---\n");
    write(p, "Tareas/A.md", &task("t-bbbbbb", ""));
    write(p, "Tareas/B.md", &task("t-bbbbbb", ""));
    // An ordinary Obsidian note elsewhere is not a problem.
    write(p, "nota.md", "---\ntags:\n  - a\n---\n");
    let v = vault(p);
    assert_eq!(v.get(&id(&v, "Rota")).unwrap().kind, NoteKind::Note);
    let mut names: Vec<String> = v
        .problems()
        .iter()
        .map(|p| p.path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, ["B.md", "Rota.md", "SinId.md"]);
    assert_eq!(read(p, "Tareas/Rota.md"), broken);
}

fn kinds(v: &Vault, title: &str) -> Vec<(LinkKind, String, bool)> {
    v.links_of(&id(v, title))
        .into_iter()
        .map(|l| (l.kind, l.text, l.target == LinkTarget::Missing))
        .collect()
}

#[test]
fn links_are_typed_and_missing_targets_are_kept() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(p, "Plan login.md", "---\ntype: plan\n---\n");
    write(p, "Tareas/Base.md", &task("t-aaaaaa", ""));
    write(p, "Fuera.md", "no es tarea");
    write(p, "img.png", "");
    write(
        p,
        "Tareas/Login.md",
        &task(
            "t-bbbbbb",
            "plan: \"[[Plan login]]\"\nblocked-by: [\"[[Base]]\", \"[[Nada]]\", \"[[Fuera]]\"]\nlinks: [\"dronte://table/l/a/users\", \"[[img.png]]\", \"quetzal://task/t-aaaaaa\", \"quetzal://task/t-zzzzzz\"]\n",
        ),
    );
    let v = vault(p);
    let links = kinds(&v, "Login");
    let has = |k, t: &str, missing| {
        assert!(
            links.contains(&(k, t.to_string(), missing)),
            "{t}: {links:?}"
        )
    };
    has(LinkKind::PerteneceA, "[[Plan login]]", false);
    has(LinkKind::Bloquea, "[[Base]]", false);
    has(LinkKind::Bloquea, "[[Nada]]", true);
    // A blocker must be a task of the same folder, as `eco_tasks` reads it.
    has(LinkKind::Bloquea, "[[Fuera]]", true);
    has(LinkKind::Referencia, "dronte://table/l/a/users", false);
    has(LinkKind::Referencia, "[[img.png]]", false);
    has(LinkKind::Referencia, "quetzal://task/t-aaaaaa", false);
    has(LinkKind::Referencia, "quetzal://task/t-zzzzzz", true);
}

#[test]
fn linked_from_covers_notes_tasks_documents_and_uris() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let notes = p.join(".selachi/notes");
    write(&notes, "tareas/Base.md", &task("t-aaaaaa", ""));
    write(
        &notes,
        "tareas/Sigue.md",
        &task("t-bbbbbb", "blocked-by: [t-aaaaaa]\n"),
    );
    write(
        &notes,
        "nota.md",
        "ver [[Base]] y quetzal://task/t-aaaaaa y selachi://chat/7",
    );
    write(p, "docs/g.md", "[[Base|la base]] dronte://query/9");
    let v = Vault::open(vec![
        Root::new(&notes, RootKind::SelachiProject { name: "p".into() }),
        Root::project_docs(p, "p", Vec::new()),
    ])
    .unwrap();
    let mut from: Vec<(String, LinkKind)> = v
        .linked_from(&id(&v, "Base"))
        .into_iter()
        .map(|i| (v.get(&i.from).unwrap().title().to_string(), i.kind))
        .collect();
    from.sort_by(|a, b| a.0.cmp(&b.0));
    from.dedup();
    assert_eq!(
        from,
        [
            ("Sigue".to_string(), LinkKind::Bloquea),
            ("g".to_string(), LinkKind::Enlaza),
            ("nota".to_string(), LinkKind::Enlaza),
        ]
    );
    for uri in ["selachi://chat/7", "dronte://query/9"] {
        assert_eq!(v.linked_from_uri(uri).len(), 1, "{uri}");
    }
}

fn renamed_project(dir: &Path) -> Vault {
    Vault::open(vec![
        Root::new(
            dir.join(".selachi/notes"),
            RootKind::SelachiProject { name: "p".into() },
        ),
        Root::project_docs(dir, "p", Vec::new()),
    ])
    .unwrap()
}

#[test]
fn renaming_with_accents_updates_blockers_and_asks_before_touching_documents() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let notes = p.join(".selachi/notes");
    write(&notes, "tareas/Diseñar esquema.md", &task("t-aaaaaa", ""));
    write(
        &notes,
        "tareas/A.md",
        &task(
            "t-bbbbbb",
            "blocked-by: [\"[[DISEÑAR ESQUEMA]]\"]\nlinks: [\"[[Diseñar esquema|el esquema]]\"]\n",
        ),
    );
    write(
        &notes,
        "tareas/B.md",
        &task("t-cccccc", "blocked-by: [Diseñar esquema, t-aaaaaa]\n"),
    );
    write(
        &notes,
        "nota.md",
        "---\nlinks:\n  - \"[[Diseñar esquema]]\"\nplan: Diseñar esquema\n---\n[[Diseñar esquema]] `[[Diseñar esquema]]`\n",
    );
    let doc = "\u{feff}Ver [[Diseñar esquema]].\r\n";
    write(p, "docs/g.md", doc);
    let mut v = renamed_project(p);

    let task_id = id(&v, "Diseñar esquema");
    let renamed = v.rename(&task_id, "Diseñar índice, v2").unwrap();
    assert!(renamed.failed.is_empty());
    assert!(read(&notes, "tareas/A.md").contains(
        "blocked-by: [\"[[Diseñar índice, v2]]\"]\nlinks: [\"[[Diseñar índice, v2|el esquema]]\"]"
    ));
    assert!(read(&notes, "tareas/B.md").contains("blocked-by: [\"Diseñar índice, v2\", t-aaaaaa]"));
    assert_eq!(
        read(&notes, "nota.md"),
        "---\nlinks:\n  - \"[[Diseñar índice, v2]]\"\nplan: \"Diseñar índice, v2\"\n---\n[[Diseñar índice, v2]] `[[Diseñar esquema]]`\n"
    );
    // eco_tasks still resolves the blockers.
    let store = eco_tasks::TaskStore::open(&notes.join("tareas"));
    for task in store
        .list()
        .tasks
        .iter()
        .filter(|t| !t.blocked_by.is_empty())
    {
        assert!(v
            .links_of(&id(&v, &task.title))
            .iter()
            .filter(|l| l.kind == LinkKind::Bloquea)
            .all(|l| l.target != LinkTarget::Missing));
    }

    // The document waits for the user.
    assert_eq!(read(p, "docs/g.md"), doc);
    let pending = renamed.documents.unwrap();
    assert_eq!(pending.documents, [id(&v, "g")]);
    let done = v.rewrite_documents(&pending);
    assert!(done.failed.is_empty());
    assert_eq!(
        read(p, "docs/g.md"),
        "\u{feff}Ver [[Diseñar índice, v2]].\r\n"
    );
}
