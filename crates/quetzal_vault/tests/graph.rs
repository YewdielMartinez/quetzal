#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use quetzal_graph::{EdgeKind, Filter, Graph, NodeKind};
use quetzal_vault::{Root, RootKind, Vault};

fn has_edge(g: &Graph, a: &str, b: &str, kind: EdgeKind) -> bool {
    let (a, b) = (g.index_of(a).unwrap(), g.index_of(b).unwrap());
    g.edges()
        .iter()
        .any(|e| e.source == a && e.target == b && e.kind == kind)
}

#[test]
fn graph_has_notes_virtual_nodes_and_edges() {
    let d = tempfile::tempdir().unwrap();
    let p = tempfile::tempdir().unwrap();
    let r = d.path();
    write(
        r,
        "A.md",
        "---\ntype: memory\nproject: Eco\nsource: dronte://c/db/t?pk=id=1\n---\n[[B]] #tag ![[pic.png]] [c](selachi://thread/7)",
    );
    write(r, "B.md", "---\nproject: eco\n---\n[[A]] [[missing]]");
    write(r, "Lone.md", "---\nsource: dronte://c/db/t\n---\n");
    write(r, "pic.png", "x");
    write(r, "unused.png", "x");
    let v = Vault::open(vec![
        Root::new(r, RootKind::Vault),
        Root::new(
            p.path(),
            RootKind::SelachiProject {
                name: "Empty".into(),
            },
        ),
    ])
    .unwrap();
    let g = v.to_graph(&Filter::default());
    let a = id(&v, "A").to_string();
    let b = id(&v, "B").to_string();

    let kind = |i: &str| g.nodes()[g.index_of(i).unwrap()].kind;
    assert_eq!(kind(&a), NodeKind::Memory);
    assert_eq!(kind("project:eco"), NodeKind::Project);
    assert_eq!(kind("project:empty"), NodeKind::Project);
    assert_eq!(kind("dronte://c/db/t"), NodeKind::Table);
    assert_eq!(kind("selachi://thread/7"), NodeKind::Chat);
    assert_eq!(kind("tag:tag"), NodeKind::Tag);
    assert_eq!(
        g.nodes()
            .iter()
            .filter(|n| n.kind == NodeKind::Attachment)
            .count(),
        1
    );
    assert!(has_edge(&g, &a, &b, EdgeKind::Link));
    assert!(has_edge(&g, &a, "project:eco", EdgeKind::Project));
    assert!(has_edge(&g, &a, "tag:tag", EdgeKind::Tag));
    assert!(has_edge(&g, &a, "dronte://c/db/t", EdgeKind::Source));
    assert!(has_edge(&g, &a, "selachi://thread/7", EdgeKind::Source));
    assert!(has_edge(
        &g,
        &id(&v, "Lone").to_string(),
        "dronte://c/db/t",
        EdgeKind::Source
    ));

    let only = v.to_graph(&Filter {
        project: Some("Eco".into()),
        ..Filter::default()
    });
    assert!(only.index_of(&b).is_some());
    assert!(only.index_of("dronte://c/db/t").is_some());
    assert!(only.index_of("tag:tag").is_some());
    assert!(only.index_of(&id(&v, "Lone").to_string()).is_none());
}

#[test]
fn tasks_plans_and_documents_have_filters_of_their_own() {
    let dir = tempfile::tempdir().unwrap();
    let write = |rel: &str, text: &str| {
        let path = dir.path().join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("vault/Ruta.md", "---\ntype: plan\n---\n");
    write(
        "vault/Tareas/Una.md",
        "---\ntype: task\nid: t-000001\nstatus: todo\nplan: \"[[Ruta]]\"\n---\n#dela-tarea\n",
    );
    write("demo/README.md", "# demo\n");
    let vault = Vault::open(vec![
        Root::new(dir.path().join("vault"), RootKind::Vault),
        Root::project_docs(dir.path().join("demo"), "demo", Vec::new()),
    ])
    .unwrap();
    let all = vault.to_graph(&Filter::default());
    let labels = |graph: &quetzal_graph::Graph| {
        let mut out: Vec<String> = graph.nodes().iter().map(|n| n.label.clone()).collect();
        out.sort();
        out
    };
    assert_eq!(
        labels(&all),
        ["#dela-tarea", "README", "Ruta", "Una", "demo"]
    );
    // `plan:` is a link.
    let at = |name: &str| all.nodes().iter().position(|n| n.label == name).unwrap();
    assert!(all
        .edges()
        .iter()
        .any(|e| (e.source, e.target) == (at("Una"), at("Ruta"))));
    let mut filter = Filter::default();
    filter.kinds.remove(&NodeKind::Task);
    filter.kinds.remove(&NodeKind::Document);
    assert_eq!(labels(&vault.to_graph(&filter)), ["Ruta", "demo"]);
}
