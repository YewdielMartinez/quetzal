#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Project documentation: what is mounted, what is left out, and that repo files are never
//! given front matter.

mod common;

use std::fs;
use std::path::Path;
use std::time::Duration;

use common::*;
use quetzal_vault::{NoteKind, Root, RootKind, Vault, VaultError, VaultWatcher};

/// A project with its notes root and documentation root, as the app mounts them.
fn project(dir: &Path, extra: &[&str]) -> Vault {
    Vault::open(vec![
        Root::new(
            dir.join(".selachi/notes"),
            RootKind::SelachiProject { name: "p".into() },
        ),
        Root::project_docs(dir, "p", extra.iter().map(|s| s.to_string()).collect()),
    ])
    .unwrap()
}

fn paths(v: &Vault) -> Vec<String> {
    let mut out: Vec<String> = v.notes().map(|n| n.rel_path.clone()).collect();
    out.sort();
    out
}

#[test]
fn only_the_documentation_of_a_project_is_mounted() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    for rel in [
        "README.md",
        "CLAUDE.md",
        "AGENTS.md",
        "CHANGELOG.md",
        "src/notes.md",
        "docs/guide.md",
        "docs/a/plans/one.md",
        "docs/specs/two.md",
        "docs/node_modules/x.md",
        "docs/target/x.md",
        "docs/.hidden/x.md",
        "wiki/w.md",
        "extra/deep/e.md",
        "extra/other.md",
    ] {
        write(p, rel, "# x");
    }
    let v = project(p, &["wiki", "extra/deep", "../outside", "node_modules"]);
    assert_eq!(
        paths(&v),
        [
            "AGENTS.md",
            "CLAUDE.md",
            "README.md",
            "docs/a/plans/one.md",
            "docs/guide.md",
            "docs/specs/two.md",
            "extra/deep/e.md",
            "wiki/w.md",
        ]
    );
    let kind = |title: &str| v.get(&id(&v, title)).unwrap().kind;
    assert_eq!(kind("one"), NoteKind::Plan);
    assert_eq!(kind("two"), NoteKind::Plan);
    assert_eq!(kind("guide"), NoteKind::Document);
    assert_eq!(kind("README"), NoteKind::Document);
    assert!(v.is_repo_document(&id(&v, "guide")));
    assert_eq!(
        v.get(&id(&v, "guide")).unwrap().project.as_deref(),
        Some("p")
    );
}

#[test]
fn gitignore_is_respected_with_nested_files_and_negation() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    fs::create_dir(p.join(".git")).unwrap();
    write(
        p,
        ".gitignore",
        "docs/*.md\n!docs/keep.md\nCLAUDE.md\ndocs/build/\n!docs/build/no.md\n",
    );
    write(p, "docs/sub/.gitignore", "secret*.md\n!secret-ok.md\n");
    for rel in [
        "README.md",
        "CLAUDE.md",
        "docs/drop.md",
        "docs/keep.md",
        "docs/build/no.md",
        "docs/sub/a.md",
        "docs/sub/secret.md",
        "docs/sub/secret-ok.md",
    ] {
        write(p, rel, "x");
    }
    let mut v = project(p, &[]);
    assert_eq!(
        paths(&v),
        [
            "README.md",
            "docs/keep.md",
            "docs/sub/a.md",
            "docs/sub/secret-ok.md"
        ]
    );
    // Events for ignored files change nothing.
    write(p, "docs/new.md", "x");
    assert!(v.apply_changes(&[p.join("docs/new.md")]).is_empty());
    // Editing a .gitignore re-reads the documentation.
    write(p, ".gitignore", "README.md\n");
    let changes = v.apply_changes(&[p.join(".gitignore")]);
    assert_eq!(changes.removed.len(), 1);
    assert!(paths(&v).contains(&"docs/drop.md".to_string()));
    assert!(!paths(&v).contains(&"README.md".to_string()));
}

/// `mklink /J` needs no privileges, unlike a symlink.
#[cfg(windows)]
fn junction(link: &Path, target: &Path) {
    let status = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
}

#[cfg(windows)]
#[test]
fn junctions_leaving_the_project_are_not_followed() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("p");
    let outside = d.path().join("outside");
    write(&outside, "secret.md", "secret");
    write(&p, "docs/a.md", "a");
    junction(&p.join("docs").join("out"), &outside);
    junction(&p.join("wiki"), &outside);
    let mut v = project(&p, &["wiki"]);
    assert_eq!(paths(&v), ["docs/a.md"]);
    let events = [
        p.join("docs/out"),
        p.join("docs/out/secret.md"),
        p.join("wiki"),
        p.join("wiki/secret.md"),
    ];
    assert!(v.apply_changes(&events).is_empty());
    assert_eq!(paths(&v), ["docs/a.md"]);
}

#[test]
fn a_repo_document_never_gets_front_matter() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(p, "README.md", "# Hola\r\n");
    write(p, "docs/g.md", "texto\n");
    let mut v = project(p, &[]);
    for title in ["README", "g"] {
        let id = id(&v, title);
        assert!(matches!(
            v.add_front_matter(&id, "type: plan"),
            Err(VaultError::RepoDocument(_))
        ));
    }
    assert_eq!(read(p, "README.md"), "# Hola\r\n");
    // A body that looks like front matter gets no `pinned:` block either.
    let g = id(&v, "g");
    v.save(&g, "---\nnot front matter").unwrap();
    assert_eq!(read(p, "docs/g.md"), "---\nnot front matter");
    // Nor do new documents.
    assert!(matches!(
        v.create_note(1, "docs/n.md", "", &[("type", "plan")], "x"),
        Err(VaultError::RepoDocument(_))
    ));
    v.create_note(1, "docs/n.md", "Another title", &[], "---\nx")
        .unwrap();
    assert_eq!(read(p, "docs/n.md"), "---\nx");
    // Outside the documentation nothing may be created through this root.
    assert!(v.create_note(1, "src/n.md", "", &[], "x").is_err());
    assert!(!p.join("src/n.md").exists());
}

#[test]
fn a_document_mounted_by_hand_is_still_protected() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(p, "docs/g.md", "texto\n");
    write(p, "apuntes/mio.md", "texto\n");
    let mut v = Vault::open(vec![
        Root::new(
            p.join(".selachi/notes"),
            RootKind::SelachiProject { name: "p".into() },
        ),
        Root::new(p.join("docs"), RootKind::Manual),
        Root::new(p.join("apuntes"), RootKind::Manual),
    ])
    .unwrap();
    let g = id(&v, "g");
    assert!(matches!(
        v.add_front_matter(&g, "type: plan"),
        Err(VaultError::RepoDocument(_))
    ));
    // A folder that is not documentation keeps behaving as before.
    let mine = id(&v, "mio");
    v.add_front_matter(&mine, "type: plan").unwrap();
    assert!(read(p, "apuntes/mio.md").starts_with("---"));
}

#[test]
fn saving_keeps_line_endings_bom_and_front_matter() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(
        p,
        "docs/crlf.md",
        "\u{feff}---\r\nk: v\r\n---\r\nuno\r\ndos\r\n",
    );
    write(p, "docs/bom.md", "\u{feff}uno\n");
    let mut v = project(p, &[]);
    let crlf = id(&v, "crlf");
    v.save(&crlf, "uno\ntres\n").unwrap();
    assert_eq!(
        read(p, "docs/crlf.md"),
        "\u{feff}---\r\nk: v\r\n---\r\nuno\r\ntres\r\n"
    );
    let bom = id(&v, "bom");
    v.save(&bom, "dos\n").unwrap();
    assert_eq!(read(p, "docs/bom.md"), "\u{feff}dos\n");
    // Saving what is already there does not touch the file.
    let before = fs::metadata(p.join("docs/bom.md"))
        .unwrap()
        .modified()
        .unwrap();
    std::thread::sleep(Duration::from_millis(30));
    v.save(&bom, "dos\n").unwrap();
    let after = fs::metadata(p.join("docs/bom.md"))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(before, after);
}

#[test]
fn a_docs_folder_created_after_opening_is_picked_up() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(p, "src/main.rs", "");
    let roots = vec![Root::project_docs(p, "p", Vec::new())];
    let mut watcher = VaultWatcher::new(&roots).unwrap();
    let mut v = Vault::open(roots).unwrap();
    assert!(paths(&v).is_empty());
    write(p, "docs/plans/new.md", "x");
    for _ in 0..20 {
        if let Some(batch) = watcher.next_batch_timeout(Duration::from_millis(500)) {
            v.apply(&batch);
        }
        if !paths(&v).is_empty() {
            break;
        }
    }
    assert_eq!(paths(&v), ["docs/plans/new.md"]);
    // And later changes inside it are seen.
    write(p, "docs/plans/second.md", "x");
    for _ in 0..20 {
        if let Some(batch) = watcher.next_batch_timeout(Duration::from_millis(500)) {
            v.apply(&batch);
        }
        if paths(&v).len() == 2 {
            break;
        }
    }
    assert_eq!(paths(&v).len(), 2);
    // Changes elsewhere in the project are not reported.
    write(p, "src/lib.rs", "");
    write(p, "notes.md", "");
    let quiet = watcher.next_batch_timeout(Duration::from_millis(600));
    assert!(quiet.is_none_or(|b| v.apply(&b).is_empty()));
}

#[test]
fn a_vault_nested_in_a_project_and_a_project_mounted_twice_stay_whole() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path();
    write(p, "README.md", "r");
    write(p, "other.md", "o");
    write(p, "docs/g.md", "g");
    write(p, "src/s.md", "s");
    let v = Vault::open(vec![
        Root::new(p, RootKind::Manual),
        Root::project_docs(p, "p", Vec::new()),
    ])
    .unwrap();
    assert_eq!(
        paths(&v),
        ["README.md", "docs/g.md", "other.md", "src/s.md"]
    );
    let root_of = |t: &str| v.get(&id(&v, t)).unwrap().root;
    assert_eq!(
        [
            root_of("README"),
            root_of("g"),
            root_of("other"),
            root_of("s")
        ],
        [1, 1, 0, 0]
    );
}
