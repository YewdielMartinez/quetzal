#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::{node, notes};
use quetzal_graph::{EdgeKind, Filter, Graph, Node, NodeKind};

fn ids(graph: &Graph) -> Vec<&str> {
    graph.nodes().iter().map(|n| n.id.as_str()).collect()
}

/// Kayro's `graph.test.ts` fixture: project, task (table), document (note), canvas (chat).
fn sample() -> Graph {
    let mut graph = Graph::default();
    let p = graph.add_node(node("p", NodeKind::Project));
    let t = graph.add_node(node("t", NodeKind::Table));
    let d = graph.add_node(node("d", NodeKind::Note));
    let c = graph.add_node(node("c", NodeKind::Chat));
    graph.add_edge(p, t, EdgeKind::Project);
    graph.add_edge(t, d, EdgeKind::Link);
    graph.add_edge(c, d, EdgeKind::Source);
    graph
}

#[test]
fn finds_neighbours_in_both_directions_and_counts_degrees() {
    let graph = sample();
    assert_eq!(graph.neighbors(2), [1, 3]);
    assert_eq!(graph.neighbors(1), [0, 2]);
    assert_eq!(graph.degree(2), 2);
    assert_eq!(graph.degree(99), 0);
    assert!(graph.neighbors(99).is_empty());
}

#[test]
fn filters_by_kind_keeping_only_edges_between_kept_nodes() {
    let filter = Filter {
        kinds: [NodeKind::Project, NodeKind::Note, NodeKind::Chat].into(),
        ..Filter::default()
    };
    let (graph, map) = sample().filtered(&filter);
    assert_eq!(ids(&graph), ["p", "d", "c"]);
    assert_eq!(map, [0, 2, 3]);
    assert_eq!(graph.edges().len(), 1);
    let edge = graph.edges()[0];
    assert_eq!(
        (edge.source, edge.target, edge.kind),
        (2, 1, EdgeKind::Source)
    );
}

#[test]
fn default_filter_keeps_everything() {
    let source = sample();
    let (graph, map) = source.filtered(&Filter::default());
    assert_eq!(graph.nodes(), source.nodes());
    assert_eq!(graph.edges(), source.edges());
    assert_eq!(map, [0, 1, 2, 3]);
}

#[test]
fn hides_orphans_after_the_other_filters() {
    let mut source = sample();
    source.add_node(node("lonely", NodeKind::Note));
    let filter = Filter {
        kinds: [NodeKind::Project, NodeKind::Note, NodeKind::Chat].into(),
        hide_orphans: true,
        ..Filter::default()
    };
    let (graph, map) = source.filtered(&filter);
    assert_eq!(ids(&graph), ["d", "c"]);
    assert_eq!(map, [2, 3]);
}

#[test]
fn filters_by_project_keeping_shared_tags_and_attachments() {
    let mut graph = Graph::default();
    let in_project = |id: &str, project: &str| Node {
        project: Some(project.to_string()),
        ..node(id, NodeKind::Note)
    };
    let a = graph.add_node(in_project("a", "x"));
    let b = graph.add_node(in_project("b", "y"));
    let used = graph.add_node(node("used", NodeKind::Tag));
    let other = graph.add_node(node("other", NodeKind::Tag));
    graph.add_node(node("free", NodeKind::Note));
    graph.add_edge(a, used, EdgeKind::Tag);
    graph.add_edge(b, other, EdgeKind::Tag);
    let filter = Filter {
        project: Some("x".to_string()),
        ..Filter::default()
    };
    assert_eq!(ids(&graph.filtered(&filter).0), ["a", "used"]);
}

#[test]
fn local_returns_the_neighbourhood_up_to_depth() {
    let graph = notes(
        &["a", "b", "c", "d", "e"],
        &[("a", "b"), ("c", "b"), ("c", "d"), ("a", "c")],
    );
    let (zero, map) = graph.local(0, 0);
    assert_eq!((ids(&zero), map), (vec!["a"], vec![0]));
    let (one, map) = graph.local(0, 1);
    assert_eq!(ids(&one), ["a", "b", "c"]);
    assert_eq!(map, [0, 1, 2]);
    assert_eq!(one.edges().len(), 3);
    assert_eq!(ids(&graph.local(0, 2).0), ["a", "b", "c", "d"]);
    assert!(graph.local(42, 2).0.nodes().is_empty());
}

#[test]
fn ignores_self_loops_duplicates_and_dangling_edges() {
    let mut graph = notes(&["a", "b"], &[("a", "b")]);
    assert!(!graph.add_edge(0, 0, EdgeKind::Link));
    assert!(!graph.add_edge(0, 1, EdgeKind::Link));
    assert!(!graph.add_edge(1, 0, EdgeKind::Link));
    assert!(!graph.add_edge(0, 7, EdgeKind::Link));
    assert_eq!(graph.edges().len(), 1);
    // A different relation between the same pair is kept, the neighbour is not repeated.
    assert!(graph.add_edge(0, 1, EdgeKind::Tag));
    assert_eq!(graph.degree(0), 2);
    assert_eq!(graph.neighbors(0), [1]);
}

#[test]
fn adding_a_known_id_returns_the_existing_node() {
    let mut graph = notes(&["a"], &[]);
    assert_eq!(graph.add_node(node("a", NodeKind::Tag)), 0);
    assert_eq!(graph.nodes().len(), 1);
    assert_eq!(graph.nodes()[0].kind, NodeKind::Note);
    assert_eq!(graph.index_of("a"), Some(0));
    assert_eq!(graph.index_of("z"), None);
}
