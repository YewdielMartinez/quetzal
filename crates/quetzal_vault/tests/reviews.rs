#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Links and review state of repo documents, and project identity.

mod common;

use std::fs;
use std::path::Path;
use std::time::Duration;

use common::*;
use quetzal_vault::{
    LinkKind, PlanStatus, ProjectLookup, ReviewState, Root, RootKind, Vault, VaultError,
};

const NOW: &str = "2026-12-24T10:00:00Z";

fn open(dir: &Path) -> Vault {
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
fn linking_and_reviewing_leave_the_document_untouched() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    let text = "\u{feff}# Plan\r\nhola\r\n";
    write(p, "docs/plans/uno.md", text);
    write(p, ".selachi/notes/nota.md", "n");
    let file = p.join("docs/plans/uno.md");
    let stamp = |f: &Path| fs::metadata(f).unwrap().modified().unwrap();
    let before = stamp(&file);
    std::thread::sleep(Duration::from_millis(30));

    let mut v = open(p);
    let doc = id(&v, "uno");
    assert_eq!(v.review_state(&doc).unwrap(), ReviewState::NotReviewed);
    v.add_document_link(&doc, "[[nota]]").unwrap();
    v.add_document_link(&doc, "dronte://query/1").unwrap();
    v.set_review(&doc, Some(PlanStatus::Approved), NOW).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), text);
    assert_eq!(stamp(&file), before);
    let stored = p.join(".selachi/notes/revisiones");
    assert_eq!(fs::read_dir(&stored).unwrap().count(), 1);
    // Linking is a first need of the project identity.
    assert!(eco_project::read(p).unwrap().is_some());

    let reviewed = ReviewState::Reviewed {
        status: Some(PlanStatus::Approved),
        at: NOW.into(),
    };
    assert_eq!(v.review_state(&doc).unwrap(), reviewed);
    // It survives a restart, and the review file is not a note or an attachment.
    let mut v = open(p);
    assert_eq!(v.review_state(&doc).unwrap(), reviewed);
    assert_eq!(v.attachments().count(), 0);
    assert_eq!(v.notes().count(), 2);
    let from: Vec<_> = v.linked_from(&id(&v, "nota"));
    assert_eq!(
        (from[0].from.clone(), from[0].kind),
        (doc.clone(), LinkKind::Referencia)
    );
    assert_eq!(v.linked_from_uri("dronte://query/1").len(), 1);

    // Line endings alone are not a change; text is.
    write(p, "docs/plans/uno.md", "# Plan\nhola\n");
    v.apply_changes(std::slice::from_ref(&file));
    assert_eq!(v.review_state(&doc).unwrap(), reviewed);
    write(p, "docs/plans/uno.md", "# Plan\nadios\n");
    v.apply_changes(std::slice::from_ref(&file));
    assert_eq!(
        v.review_state(&doc).unwrap(),
        ReviewState::Changed {
            status: Some(PlanStatus::Approved),
            at: NOW.into()
        }
    );
    v.remove_document_link(&doc, "[[nota]]").unwrap();
    assert!(v.linked_from(&id(&v, "nota")).is_empty());
}

#[test]
fn review_files_written_elsewhere_are_noticed_and_broken_ones_are_kept() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(p, "docs/a.md", "a");
    let mut v = open(p);
    let doc = id(&v, "a");
    let mut other = open(p);
    other.set_review(&doc, None, NOW).unwrap();
    let folder = p.join(".selachi/notes/revisiones");
    let file = fs::read_dir(&folder)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let changes = v.apply_changes(std::slice::from_ref(&file));
    assert_eq!(changes.updated, std::slice::from_ref(&doc));
    assert!(matches!(
        v.review_state(&doc).unwrap(),
        ReviewState::Reviewed { .. }
    ));

    fs::write(&file, "{roto").unwrap();
    v.apply_changes(std::slice::from_ref(&file));
    assert_eq!(v.problems().len(), 1);
    assert!(v.add_document_link(&doc, "[[x]]").is_err());
    assert_eq!(fs::read_to_string(&file).unwrap(), "{roto");

    // Unknown keys survive a write.
    fs::write(
        &file,
        r#"{"version":1,"document":"docs/a.md","comments":[1]}"#,
    )
    .unwrap();
    v.apply_changes(std::slice::from_ref(&file));
    v.add_document_link(&doc, "[[x]]").unwrap();
    assert!(fs::read_to_string(&file).unwrap().contains("comments"));
}

#[test]
fn only_documents_take_document_links_and_renaming_moves_the_review() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(p, "docs/a.md", "a");
    write(p, ".selachi/notes/n.md", "n");
    let mut v = open(p);
    assert!(matches!(
        v.add_document_link(&id(&v, "n"), "[[a]]"),
        Err(VaultError::NotADocument(_))
    ));
    let doc = id(&v, "a");
    v.set_review(&doc, None, NOW).unwrap();
    let renamed = v.rename(&doc, "b").unwrap();
    assert!(matches!(
        v.review_state(&renamed.id).unwrap(),
        ReviewState::Reviewed { .. }
    ));
    assert!(matches!(
        open(p).review_state(&renamed.id).unwrap(),
        ReviewState::Reviewed { .. }
    ));
    // A README cannot be renamed out of the documentation.
    write(p, "README.md", "r");
    v.apply_changes(&[p.join("README.md")]);
    assert!(v.rename(&id(&v, "README"), "Leeme").is_err());
    assert!(p.join("README.md").is_file());
}

#[test]
fn projects_are_found_by_id_and_copies_are_a_conflict() {
    let d = tempfile::tempdir().unwrap();
    let (a, b, c) = (d.path().join("a"), d.path().join("b"), d.path().join("c"));
    for dir in [&a, &b, &c] {
        fs::create_dir_all(dir).unwrap();
    }
    let file = eco_project::ensure(&a, "A").unwrap();
    fs::create_dir_all(b.join(".selachi")).unwrap();
    fs::copy(
        a.join(".selachi/project.json"),
        b.join(".selachi/project.json"),
    )
    .unwrap();
    let mount = |dirs: &[&std::path::PathBuf]| {
        Vault::open(
            dirs.iter()
                .map(|d| Root::project_docs(d, "n", Vec::new()))
                .collect(),
        )
        .unwrap()
    };
    let one = mount(&[&a, &c]).project_index();
    assert!(matches!(one.lookup(&file.id), ProjectLookup::Found(found) if found.path == a));
    assert!(one.conflicts().is_empty());
    let two = mount(&[&a, &b, &c]).project_index();
    assert!(matches!(two.lookup(&file.id), ProjectLookup::Conflict(all) if all.len() == 2));
    assert_eq!(two.conflicts().len(), 1);
    // Scanning creates nothing.
    assert!(!c.join(".selachi").exists());
}

#[test]
fn a_vault_plan_takes_comments_and_a_review_without_being_touched() {
    let dir = tempfile::tempdir().unwrap();
    let text = "---\ntype: plan\nstatus: draft\n---\n## Alcance\nx\n";
    std::fs::write(dir.path().join("Plan.md"), text).unwrap();
    let roots = vec![Root::new(dir.path(), RootKind::Vault)];
    let mut vault = Vault::open(roots.clone()).unwrap();
    let id = vault.resolve_link("Plan").unwrap();
    vault
        .add_comment(
            &id,
            Some(("h-1", "Alcance")),
            " corto ",
            "2026-12-24T10:00:00Z",
        )
        .unwrap();
    vault
        .add_comment(&id, None, "todo", "2026-12-24T10:01:00Z")
        .unwrap();
    vault.set_review(&id, None, "2026-12-24T10:02:00Z").unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.path().join("Plan.md")).unwrap(),
        text
    );
    assert!(!dir.path().join(".selachi/project.json").exists());

    // Read back from disk; the review files are not part of the vault's content.
    let mut vault = Vault::open(roots).unwrap();
    assert_eq!(vault.attachments().count(), 0);
    let comments = vault.comments(&id);
    assert_eq!(comments.len(), 2);
    assert_eq!(
        (comments[0].title.as_str(), comments[0].text.as_str()),
        ("Alcance", "corto")
    );
    vault.remove_comment(&id, comments[0].id).unwrap();
    assert_eq!(vault.comments(&id).len(), 1);

    // A change of state is not a change of the text; a change of the text is.
    let path = dir.path().join("Plan.md");
    std::fs::write(&path, text.replace("draft", "approved")).unwrap();
    vault.apply_changes(std::slice::from_ref(&path));
    assert!(matches!(
        vault.review_state(&id),
        Ok(ReviewState::Reviewed { .. })
    ));
    std::fs::write(&path, text.replace("\nx\n", "\ny\n")).unwrap();
    vault.apply_changes(&[path]);
    assert!(matches!(
        vault.review_state(&id),
        Ok(ReviewState::Changed { .. })
    ));
}

#[test]
fn a_task_belongs_to_the_plan_of_its_own_project() {
    let dir = tempfile::tempdir().unwrap();
    let write = |rel: &str, text: &str| {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let mut roots = Vec::new();
    for name in ["a", "b"] {
        write(&format!("{name}/docs/plans/Ruta.md"), "## Uno\n");
        write(
            &format!("{name}/.selachi/notes/tareas/T {name}.md"),
            &format!("---\ntype: task\nid: t-00000{name}\nstatus: todo\nplan: \"[[Ruta]]\"\n---\n"),
        );
        let project = dir.path().join(name);
        roots.push(Root::new(
            project.join(".selachi/notes"),
            RootKind::SelachiProject { name: name.into() },
        ));
        roots.push(Root::project_docs(project, name, Vec::new()));
    }
    let vault = Vault::open(roots).unwrap();
    let tasks = vault.plan_tasks();
    assert_eq!(tasks.len(), 2);
    for (plan, tasks) in tasks {
        let project = vault.get(&plan).unwrap().project.clone().unwrap();
        assert_eq!(
            vault.get(&tasks[0]).unwrap().title(),
            format!("T {project}")
        );
        assert_eq!(
            vault.link_text(&tasks[0], &plan).as_deref(),
            Some("[[Ruta]]")
        );
    }
}
