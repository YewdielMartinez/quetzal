use super::*;
use quetzal_vault::Root;

#[test]
fn candidates_come_from_the_vault_and_mounted_projects() {
    let dir = tempfile::tempdir().unwrap();
    let write = |rel: &str, text: &str| {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("v/Actual.md", "#idea");
    write(
        "v/a/Dup.md",
        "#idea ver [c](dronte://table/Demo/main/clientes)",
    );
    write(
        "v/b/Dup.md",
        "---\ntarget: dronte://Demo/main/pedidos\n---\n",
    );
    write("web/.selachi/notes/Plan.md", "dronte://query/7");
    let vault = Vault::open(vec![
        Root::new(dir.path().join("v"), RootKind::Vault),
        Root::new(
            dir.path().join("web/.selachi/notes"),
            RootKind::SelachiProject { name: "Web".into() },
        ),
    ])
    .unwrap();
    let current = vault.resolve_link("Actual").unwrap();

    let notes = notes(&vault, &current);
    let mut inserts: Vec<&str> = notes.iter().map(|c| c.insert.as_str()).collect();
    inserts.sort_unstable();
    assert_eq!(inserts, ["Plan", "a/Dup", "b/Dup"]);
    for c in &notes {
        assert!(vault.resolve_link(&c.insert).is_some(), "{}", c.insert);
    }

    // Boards: their name, with the extension when a note has it.
    for rel in ["v/Pizarras/Mapa.excalidraw", "v/Pizarras/Plan.excalidraw"] {
        write(rel, r#"{"type":"excalidraw","version":2,"elements":[]}"#);
    }
    write("v/Plan.md", "x");
    let alone = Vault::open(vec![Root::new(dir.path().join("v"), RootKind::Vault)]).unwrap();
    let here = alone.resolve_link("Actual").unwrap();
    let mut found: Vec<String> = boards(&alone, &here)
        .into_iter()
        .map(|c| c.insert)
        .collect();
    found.sort_unstable();
    assert_eq!(found, ["Mapa", "Plan.excalidraw"]);

    let tags = tags(&vault);
    assert_eq!(
        (tags[0].label.as_str(), tags[0].detail.as_str()),
        ("idea", "2 notas")
    );

    let mentions = mentions(&vault);
    let labels: Vec<&str> = mentions.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, ["Web", "clientes", "pedidos"]);
    assert!(mentions[0].insert.starts_with("[Web](selachi://project/"));
    assert!(!mentions[0].insert.contains(' '));
    assert!(mentions[0].insert[6..mentions[0].insert.len() - 1]
        .parse::<LinkUri>()
        .is_ok());
    assert_eq!(
        mentions[1].insert,
        "[clientes](dronte://table/Demo/main/clientes)"
    );
}
