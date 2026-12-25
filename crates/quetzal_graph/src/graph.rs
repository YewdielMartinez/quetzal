//! Nodes, edges and the queries the graph view needs.

use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NodeKind {
    Note,
    Memory,
    Project,
    Table,
    Chat,
    Tag,
    Attachment,
    Task,
    Plan,
    /// A file of a project's documentation.
    Document,
    /// A whiteboard.
    Board,
}

impl NodeKind {
    pub const ALL: [NodeKind; 11] = [
        Self::Note,
        Self::Memory,
        Self::Task,
        Self::Plan,
        Self::Document,
        Self::Board,
        Self::Project,
        Self::Table,
        Self::Chat,
        Self::Tag,
        Self::Attachment,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum EdgeKind {
    Link,
    Source,
    Tag,
    /// Membership in a project: a structural relation, drawn shorter.
    Project,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    /// Stable identity; layout positions survive updates through it.
    pub id: String,
    pub kind: NodeKind,
    pub label: String,
    pub project: Option<String>,
}

/// Id prefix of the nodes that are whiteboards. It is part of the id, not a [`NodeKind`], so a
/// cloned or filtered graph keeps telling them apart.
pub const BOARD_PREFIX: &str = "board:";

impl Node {
    pub fn is_board(&self) -> bool {
        self.id.starts_with(BOARD_PREFIX)
    }
}

/// A relation between two node indices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edge {
    pub source: usize,
    pub target: usize,
    pub kind: EdgeKind,
}

/// What [`Graph::filtered`] keeps. The default keeps everything.
#[derive(Clone, Debug)]
pub struct Filter {
    pub kinds: HashSet<NodeKind>,
    /// Keep only this project's nodes, plus the tags and attachments without a
    /// project that are connected to them.
    pub project: Option<String>,
    /// Drop nodes left without edges by the other filters.
    pub hide_orphans: bool,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            kinds: NodeKind::ALL.into(),
            project: None,
            hide_orphans: false,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    ids: HashMap<String, usize>,
    /// Unordered pair and kind of every edge, for deduplication.
    seen: HashSet<(usize, usize, EdgeKind)>,
    adjacency: Vec<Vec<usize>>,
    degrees: Vec<usize>,
}

impl Graph {
    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub fn edges(&self) -> &[Edge] {
        &self.edges
    }

    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.ids.get(id).copied()
    }

    /// Adds a node and returns its index. A known id keeps the existing node.
    pub fn add_node(&mut self, node: Node) -> usize {
        if let Some(index) = self.index_of(&node.id) {
            return index;
        }
        let index = self.nodes.len();
        self.ids.insert(node.id.clone(), index);
        self.nodes.push(node);
        self.adjacency.push(Vec::new());
        self.degrees.push(0);
        index
    }

    /// Adds an edge. Returns `false` for self loops, unknown indices and
    /// repeats of the same kind between the same pair, in either direction.
    pub fn add_edge(&mut self, source: usize, target: usize, kind: EdgeKind) -> bool {
        let len = self.nodes.len();
        if source == target || source >= len || target >= len {
            return false;
        }
        if !self
            .seen
            .insert((source.min(target), source.max(target), kind))
        {
            return false;
        }
        self.edges.push(Edge {
            source,
            target,
            kind,
        });
        for (from, to) in [(source, target), (target, source)] {
            self.degrees[from] += 1;
            if !self.adjacency[from].contains(&to) {
                self.adjacency[from].push(to);
            }
        }
        true
    }

    /// Number of edges at a node; 0 for an unknown index.
    pub fn degree(&self, index: usize) -> usize {
        self.degrees.get(index).copied().unwrap_or(0)
    }

    /// Distinct neighbours in either direction, in the order they were linked.
    pub fn neighbors(&self, index: usize) -> &[usize] {
        self.adjacency.get(index).map_or(&[], Vec::as_slice)
    }

    /// Subgraph matching the filter, and for each of its nodes the index in `self`.
    pub fn filtered(&self, filter: &Filter) -> (Graph, Vec<usize>) {
        let kind_ok: Vec<bool> = self
            .nodes
            .iter()
            .map(|node| filter.kinds.contains(&node.kind))
            .collect();
        let mut keep = kind_ok.clone();
        if let Some(project) = &filter.project {
            let own: Vec<bool> = self
                .nodes
                .iter()
                .zip(&kind_ok)
                .map(|(node, &ok)| ok && node.project.as_ref() == Some(project))
                .collect();
            for (i, node) in self.nodes.iter().enumerate() {
                let shared = node.project.is_none()
                    && matches!(node.kind, NodeKind::Tag | NodeKind::Attachment)
                    && self.neighbors(i).iter().any(|&n| own[n]);
                keep[i] = own[i] || (kind_ok[i] && shared);
            }
        }
        if filter.hide_orphans {
            keep = (0..self.nodes.len())
                .map(|i| keep[i] && self.neighbors(i).iter().any(|&n| keep[n]))
                .collect();
        }
        self.subgraph(&keep)
    }

    /// Nodes within `depth` steps of `center` (and the edges among them), with
    /// the index map of [`Graph::filtered`]. Empty for an unknown center.
    pub fn local(&self, center: usize, depth: usize) -> (Graph, Vec<usize>) {
        let mut keep = vec![false; self.nodes.len()];
        let mut frontier = Vec::new();
        if let Some(slot) = keep.get_mut(center) {
            *slot = true;
            frontier.push(center);
        }
        for _ in 0..depth {
            if frontier.is_empty() {
                break;
            }
            let mut next = Vec::new();
            for &node in &frontier {
                for &neighbor in self.neighbors(node) {
                    if !keep[neighbor] {
                        keep[neighbor] = true;
                        next.push(neighbor);
                    }
                }
            }
            frontier = next;
        }
        self.subgraph(&keep)
    }

    fn subgraph(&self, keep: &[bool]) -> (Graph, Vec<usize>) {
        let mut graph = Graph::default();
        let mut map = Vec::new();
        let mut new_index = vec![usize::MAX; self.nodes.len()];
        for (old, node) in self.nodes.iter().enumerate() {
            if keep[old] {
                new_index[old] = graph.add_node(node.clone());
                map.push(old);
            }
        }
        for edge in &self.edges {
            if keep[edge.source] && keep[edge.target] {
                graph.add_edge(new_index[edge.source], new_index[edge.target], edge.kind);
            }
        }
        (graph, map)
    }
}
