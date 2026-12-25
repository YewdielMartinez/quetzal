//! Conversion to the graph view's model.

use std::collections::HashMap;

use quetzal_graph::{EdgeKind, Filter, Graph, Node, NodeKind, BOARD_PREFIX};

use crate::board_query::CANVAS_URI;
use crate::boards::BoardRecord;
use crate::links::{LinkKind, LinkTarget};
use crate::model::{NoteKind, NoteRecord};
use crate::scan::{key, Entry};
use crate::vault::Vault;

/// The virtual node of a URI: `(id, kind, label)`.
fn virtual_node(uri: &str) -> Option<(String, NodeKind, String)> {
    let id = uri.split(['?', '#']).next()?.trim_end_matches('/');
    let (scheme, path) = id.split_once("://")?;
    let parts: Vec<&str> = path.split('/').collect();
    let last = parts.last().filter(|p| !p.is_empty())?;
    let (kind, label) = match scheme {
        "dronte" => (NodeKind::Table, (*last).to_string()),
        "selachi" if matches!(parts[0], "thread" | "chat") => {
            (NodeKind::Chat, format!("{} {last}", parts[0]))
        }
        _ => return None,
    };
    Some((id.to_string(), kind, label))
}

fn node_kind(kind: NoteKind) -> NodeKind {
    match kind {
        NoteKind::Memory => NodeKind::Memory,
        NoteKind::Task => NodeKind::Task,
        NoteKind::Plan => NodeKind::Plan,
        NoteKind::Document => NodeKind::Document,
        _ => NodeKind::Note,
    }
}

impl Vault {
    /// Notes plus the virtual nodes (projects, tags, Dronte tables, Selachi chats and linked
    /// attachments), then filtered. Note node ids are [`NoteId`](crate::NoteId) strings.
    pub fn to_graph(&self, filter: &Filter) -> Graph {
        self.graph(filter, false)
    }

    /// [`Vault::to_graph`] plus one node per board ([`Node::is_board`], of kind
    /// [`NodeKind::Board`], left out when the filter does) with the edges from and to it.
    pub fn to_graph_with_boards(&self, filter: &Filter) -> Graph {
        self.graph(filter, true)
    }

    /// The board behind a node of [`Vault::to_graph_with_boards`].
    pub fn board_of_node(&self, node_id: &str) -> Option<&BoardRecord> {
        let id = node_id.strip_prefix(BOARD_PREFIX)?;
        self.boards().find(|b| b.id.as_str() == id)
    }

    fn graph(&self, filter: &Filter, with_boards: bool) -> Graph {
        let mut graph = Graph::default();
        let projects = self.project_names();
        let project_of = |note: &NoteRecord| {
            note.project
                .as_ref()
                .and_then(|p| projects.get(&p.to_lowercase()))
                .cloned()
        };
        for (lower, name) in &projects {
            graph.add_node(Node {
                id: format!("project:{lower}"),
                kind: NodeKind::Project,
                label: name.clone(),
                project: Some(name.clone()),
            });
        }
        // Tasks, plans and documents switched off are left out whole: with their tags and
        // references, which would otherwise stay behind as loose nodes.
        let notes: Vec<&NoteRecord> = self
            .notes()
            .filter(|n| match node_kind(n.kind) {
                NodeKind::Note | NodeKind::Memory => true,
                kind => filter.kinds.contains(&kind),
            })
            .collect();
        let indices: Vec<usize> = notes
            .iter()
            .map(|note| {
                graph.add_node(Node {
                    id: note.id.to_string(),
                    kind: node_kind(note.kind),
                    label: note.title().to_string(),
                    project: project_of(note),
                })
            })
            .collect();

        // Nodes for every board first, so that links between notes and boards find them.
        let boards: Vec<(&BoardRecord, usize)> = self
            .boards()
            .filter(|_| with_boards && filter.kinds.contains(&NodeKind::Board))
            .map(|board| {
                let index = graph.add_node(Node {
                    id: format!("{BOARD_PREFIX}{}", board.id.as_str()),
                    kind: NodeKind::Board,
                    label: board.title().to_string(),
                    project: board
                        .project
                        .as_ref()
                        .and_then(|p| projects.get(&p.to_lowercase()))
                        .cloned(),
                });
                (board, index)
            })
            .collect();
        let board_nodes: HashMap<&std::path::Path, usize> =
            boards.iter().map(|(b, i)| (b.path(), *i)).collect();

        // Embeds name files with their extension, by path suffix or bare name.
        let mut files: HashMap<String, &str> = HashMap::new();
        for (file_key, entry) in &self.files {
            if let Entry::File(file) = entry {
                let name = file.rel_path.rsplit('/').next().unwrap_or_default();
                files.entry(name.to_lowercase()).or_insert(file_key);
                files.insert(file.rel_path.to_lowercase(), file_key);
            }
        }

        // A virtual node shared between projects takes the filtered one when it has it.
        let mut shared: HashMap<String, Option<String>> = HashMap::new();
        for note in &notes {
            let project = project_of(note);
            for uri in note.source.iter().chain(&note.references) {
                if let Some((id, ..)) = virtual_node(uri) {
                    let slot = shared.entry(id).or_default();
                    if slot.is_none() || (project.is_some() && project == filter.project) {
                        slot.clone_from(&project);
                    }
                }
            }
        }

        for (note, &from) in notes.iter().zip(&indices) {
            for link in &note.links {
                if let Some(to) = self.resolve_from_root(link, Some(note.root)) {
                    if let Some(to) = graph.index_of(to.id.as_str()) {
                        graph.add_edge(from, to, EdgeKind::Link);
                    }
                    continue;
                }
                if let Some(&to) = self
                    .board_by_name(link, Some(note.root))
                    .and_then(|b| board_nodes.get(b.path()))
                {
                    graph.add_edge(from, to, EdgeKind::Link);
                    continue;
                }
                let target = link.split('#').next().unwrap_or(link).trim().to_lowercase();
                let Some(Entry::File(file)) = files.get(&target).and_then(|k| self.files.get(*k))
                else {
                    continue;
                };
                let to = graph.add_node(Node {
                    id: format!("file:{}", key(&file.path)),
                    kind: NodeKind::Attachment,
                    label: file.rel_path.clone(),
                    project: None,
                });
                graph.add_edge(from, to, EdgeKind::Link);
            }
            // `plan`, `blocked-by`, `links` and the links kept beside a document.
            let canvas = |uri: &String| uri.starts_with(CANVAS_URI);
            if !note.typed.is_empty()
                || !self.stored_links(note).is_empty()
                || (with_boards && note.references.iter().any(canvas))
            {
                for (kind, text) in self.raw_links(note) {
                    if kind == LinkKind::Enlaza && !canvas(&text) {
                        continue;
                    }
                    let to = match self.resolve(note, kind, &text) {
                        LinkTarget::Note(to) => graph.index_of(to.as_str()),
                        LinkTarget::File(path) => board_nodes.get(path.as_path()).copied(),
                        _ => None,
                    };
                    if let Some(to) = to {
                        graph.add_edge(from, to, EdgeKind::Link);
                    }
                }
            }
            if let Some(project) = &note.project {
                if let Some(to) = graph.index_of(&format!("project:{}", project.to_lowercase())) {
                    graph.add_edge(from, to, EdgeKind::Project);
                }
            }
            for tag in &note.tags {
                let to = graph.add_node(Node {
                    id: format!("tag:{}", tag.to_lowercase()),
                    kind: NodeKind::Tag,
                    label: format!("#{tag}"),
                    project: None,
                });
                graph.add_edge(from, to, EdgeKind::Tag);
            }
            for uri in note.source.iter().chain(&note.references) {
                if let Some((id, kind, label)) = virtual_node(uri) {
                    let project = shared.get(&id).cloned().flatten();
                    let to = graph.add_node(Node {
                        id,
                        kind,
                        label,
                        project,
                    });
                    graph.add_edge(from, to, EdgeKind::Source);
                }
            }
        }
        for &(board, from) in &boards {
            let project = graph.nodes()[from].project.clone();
            if let Some(name) = &project {
                if let Some(to) = graph.index_of(&format!("project:{}", name.to_lowercase())) {
                    graph.add_edge(from, to, EdgeKind::Project);
                }
            }
            for link in &board.links {
                if let Some((id, kind, label)) = virtual_node(link) {
                    let project = shared.get(&id).cloned().unwrap_or_else(|| project.clone());
                    let to = graph.add_node(Node {
                        id,
                        kind,
                        label,
                        project,
                    });
                    graph.add_edge(from, to, EdgeKind::Source);
                    continue;
                }
                let to = match self.resolve_at(board.root, None, LinkKind::Enlaza, link) {
                    LinkTarget::Note(to) => graph.index_of(to.as_str()),
                    LinkTarget::File(path) => board_nodes.get(path.as_path()).copied(),
                    _ => None,
                };
                if let Some(to) = to {
                    graph.add_edge(from, to, EdgeKind::Link);
                }
            }
        }
        graph.filtered(filter).0
    }
}
