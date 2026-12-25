#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use quetzal_graph::{EdgeKind, Graph, Node, NodeKind};

pub fn node(id: &str, kind: NodeKind) -> Node {
    Node {
        id: id.to_string(),
        kind,
        label: id.to_string(),
        project: None,
    }
}

/// Graph of notes with the given ids and `Link` edges.
pub fn notes(ids: &[&str], edges: &[(&str, &str)]) -> Graph {
    let mut graph = Graph::default();
    for id in ids {
        graph.add_node(node(id, NodeKind::Note));
    }
    for (a, b) in edges {
        let a = graph.index_of(a).unwrap();
        let b = graph.index_of(b).unwrap();
        graph.add_edge(a, b, EdgeKind::Link);
    }
    graph
}

/// Deterministic connected graph: a random tree plus random extra edges.
pub fn random_graph(nodes: usize, edges: usize) -> Graph {
    let mut graph = Graph::default();
    for i in 0..nodes {
        graph.add_node(node(&format!("n{i}"), NodeKind::Note));
    }
    let mut seed = 0x2545_f491_u64;
    let mut next = move |bound: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % bound as u64) as usize
    };
    for i in 1..nodes {
        let parent = next(i);
        graph.add_edge(parent, i, EdgeKind::Link);
    }
    while graph.edges().len() < edges {
        let (a, b) = (next(nodes), next(nodes));
        graph.add_edge(a, b, EdgeKind::Link);
    }
    graph
}
