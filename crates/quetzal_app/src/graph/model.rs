//! What the graph view shows and where: filters, local graph, camera and hit testing. No GPUI.

use std::collections::{BTreeSet, HashSet};

use quetzal_graph::view::Camera;
use quetzal_graph::{Filter, Graph, NodeKind};

use crate::settings::GraphPrefs;

/// Depths the local graph offers.
pub const DEPTHS: [usize; 3] = [1, 2, 3];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Global,
    Local,
}

/// A switch of the toolbar that is a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pref {
    Tags,
    Attachments,
    Orphans,
    Tasks,
    Plans,
    Documents,
    Boards,
}

impl Pref {
    pub fn flag(self, prefs: &mut GraphPrefs) -> &mut bool {
        match self {
            Self::Tags => &mut prefs.tags,
            Self::Attachments => &mut prefs.attachments,
            Self::Orphans => &mut prefs.orphans,
            Self::Tasks => &mut prefs.tasks,
            Self::Plans => &mut prefs.plans,
            Self::Documents => &mut prefs.documents,
            Self::Boards => &mut prefs.boards,
        }
    }
}

/// The choices made in the graph's toolbar. The other switches are settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choices {
    pub mode: Mode,
    pub depth: usize,
    /// Node the local graph is centred on; `None` follows the open note.
    pub focus: Option<String>,
    pub search: String,
    pub project: Option<String>,
    /// Kinds switched off in the legend (tags and attachments are [`GraphPrefs`]).
    pub hidden: HashSet<NodeKind>,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            mode: Mode::Global,
            depth: 1,
            focus: None,
            search: String::new(),
            project: None,
            hidden: HashSet::new(),
        }
    }
}

impl Choices {
    pub fn shows(&self, kind: NodeKind, prefs: &GraphPrefs) -> bool {
        match kind {
            NodeKind::Tag => prefs.tags,
            NodeKind::Attachment => prefs.attachments,
            NodeKind::Task => prefs.tasks,
            NodeKind::Plan => prefs.plans,
            NodeKind::Document => prefs.documents,
            NodeKind::Board => prefs.boards,
            kind => !self.hidden.contains(&kind),
        }
    }

    /// The part of the choices the index applies. When it changes, the graph is rebuilt.
    pub fn vault_filter(&self, prefs: &GraphPrefs) -> Filter {
        Filter {
            kinds: NodeKind::ALL
                .into_iter()
                .filter(|&k| self.shows(k, prefs))
                .collect(),
            project: self.project.clone(),
            // A local graph is about one node: it stays even without links.
            hide_orphans: !prefs.orphans && self.mode == Mode::Global,
        }
    }

    /// The node a local graph is built around.
    pub fn center<'a>(&'a self, current: Option<&'a str>) -> Option<&'a str> {
        self.focus.as_deref().or(current)
    }

    /// The graph to lay out, from the one the index gave for [`Choices::vault_filter`].
    pub fn derive(&self, base: &Graph, current: Option<&str>) -> Graph {
        let local;
        let graph = match self.mode {
            Mode::Global => base,
            Mode::Local => {
                let center = self.center(current).and_then(|id| base.index_of(id));
                local = center.map_or_else(Graph::default, |c| base.local(c, self.depth).0);
                &local
            }
        };
        let needle = fold(self.search.trim());
        if needle.is_empty() {
            return graph.clone();
        }
        let mut found = Graph::default();
        let mut new_index = vec![None; graph.nodes().len()];
        for (old, node) in graph.nodes().iter().enumerate() {
            if fold(&node.label).contains(&needle) {
                new_index[old] = Some(found.add_node(node.clone()));
            }
        }
        for edge in graph.edges() {
            if let (Some(a), Some(b)) = (new_index[edge.source], new_index[edge.target]) {
                found.add_edge(a, b, edge.kind);
            }
        }
        found
    }
}

/// Lower case without Spanish accents, so "diseno" finds "Diseño".
fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'ä' => 'a',
            'é' | 'è' | 'ë' => 'e',
            'í' | 'ì' | 'ï' => 'i',
            'ó' | 'ò' | 'ö' => 'o',
            'ú' | 'ù' | 'ü' => 'u',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// Projects for the selector, sorted and without repeats; the chosen one is always there.
pub fn project_options(projects: Vec<String>, chosen: Option<&String>) -> Vec<String> {
    let mut set: BTreeSet<String> = projects.into_iter().collect();
    set.extend(chosen.cloned());
    set.into_iter().collect()
}

/// A world point in pixels from the top left of a canvas of `size`.
pub fn to_screen(camera: Camera, size: [f32; 2], world: [f32; 2]) -> [f32; 2] {
    [
        size[0] / 2.0 + camera.x + world[0] * camera.k,
        size[1] / 2.0 + camera.y + world[1] * camera.k,
    ]
}

/// The inverse of [`to_screen`].
pub fn to_world(camera: Camera, size: [f32; 2], screen: [f32; 2]) -> [f32; 2] {
    [
        (screen[0] - size[0] / 2.0 - camera.x) / camera.k,
        (screen[1] - size[1] / 2.0 - camera.y) / camera.k,
    ]
}

/// Smallest clickable radius on screen.
const HIT_PX: f32 = 7.0;

/// The node under a world point at zoom `k`. Small nodes keep a minimum target on screen;
/// of several, the one whose centre is closest relative to its size.
pub fn hit(
    positions: &[[f32; 2]],
    radius: impl Fn(usize) -> f32,
    k: f32,
    point: [f32; 2],
) -> Option<usize> {
    positions
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let reach = (radius(i) + 2.0 / k).max(HIT_PX / k);
            let score = (p[0] - point[0]).hypot(p[1] - point[1]) / reach;
            (score <= 1.0).then_some((i, score))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quetzal_graph::view::zoom_around;
    use quetzal_graph::{EdgeKind, Node};
    use quetzal_vault::{Root, RootKind, Vault};

    const CAMERA: Camera = Camera {
        x: 30.0,
        y: -10.0,
        k: 2.0,
    };

    #[test]
    fn screen_and_world_are_inverses_and_zoom_holds_the_cursor() {
        let size = [800.0, 600.0];
        assert_eq!(to_screen(CAMERA, size, [5.0, 5.0]), [440.0, 300.0]);
        assert_eq!(to_world(CAMERA, size, [440.0, 300.0]), [5.0, 5.0]);
        let cursor = [123.0, 456.0];
        let under = to_world(CAMERA, size, cursor);
        let zoomed = zoom_around(CAMERA, 1.7, cursor[0] - 400.0, cursor[1] - 300.0);
        let after = to_screen(zoomed, size, under);
        assert!((after[0] - cursor[0]).abs() < 0.01 && (after[1] - cursor[1]).abs() < 0.01);
    }

    #[test]
    fn hit_testing_prefers_the_closest_and_keeps_a_minimum_target() {
        let positions = [[0.0, 0.0], [20.0, 0.0]];
        let radius = |_| 4.0;
        assert_eq!(hit(&positions, radius, 1.0, [3.0, 0.0]), Some(0));
        assert_eq!(hit(&positions, radius, 1.0, [17.0, 0.0]), Some(1));
        assert_eq!(hit(&positions, radius, 1.0, [10.0, 0.0]), None);
        // Zoomed far out a 4 unit node is under a pixel, but still clickable.
        assert_eq!(hit(&positions, radius, 0.1, [-50.0, 0.0]), Some(0));
        assert_eq!(hit(&[], radius, 1.0, [0.0, 0.0]), None);
    }

    fn chain(ids: &[&str]) -> Graph {
        let mut graph = Graph::default();
        for id in ids {
            graph.add_node(Node {
                id: (*id).into(),
                kind: NodeKind::Note,
                label: (*id).into(),
                project: None,
            });
        }
        for i in 1..ids.len() {
            graph.add_edge(i - 1, i, EdgeKind::Link);
        }
        graph
    }

    fn ids(graph: &Graph) -> Vec<&str> {
        graph.nodes().iter().map(|n| n.id.as_str()).collect()
    }

    #[test]
    fn local_depth_focus_and_search() {
        let base = chain(&["a", "b", "c", "d", "e", "Diseño"]);
        let mut choices = Choices {
            mode: Mode::Local,
            ..Choices::default()
        };
        assert_eq!(ids(&choices.derive(&base, Some("c"))), ["b", "c", "d"]);
        choices.depth = 2;
        assert_eq!(choices.derive(&base, Some("c")).nodes().len(), 5);
        choices.focus = Some("a".into());
        assert_eq!(ids(&choices.derive(&base, Some("c"))), ["a", "b", "c"]);
        choices.focus = None;
        assert!(choices.derive(&base, None).nodes().is_empty());
        choices.mode = Mode::Global;
        assert_eq!(choices.derive(&base, None).nodes().len(), 6);
        choices.search = "diseno".into();
        assert_eq!(ids(&choices.derive(&base, None)), ["Diseño"]);
    }

    #[test]
    fn choices_become_the_vault_filter() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        write(
            "A.md",
            "---\nproject: demo\ntype: memory\n---\n[[B]] #uno dronte://c/d/t",
        );
        write("B.md", "selachi://chat/1");
        write("Sola.md", "nada");
        let vault = Vault::open(vec![Root::new(dir.path(), RootKind::Vault)]).unwrap();
        let labels = |choices: &Choices, prefs: &GraphPrefs| {
            let graph = vault.to_graph(&choices.vault_filter(prefs));
            let mut all: Vec<String> = graph.nodes().iter().map(|n| n.label.clone()).collect();
            all.sort();
            all
        };
        let mut choices = Choices::default();
        let mut prefs = GraphPrefs::default();
        assert_eq!(
            labels(&choices, &prefs),
            ["A", "B", "Sola", "chat 1", "demo", "t"]
        );
        prefs.tags = true;
        prefs.orphans = false;
        assert_eq!(
            labels(&choices, &prefs),
            ["#uno", "A", "B", "chat 1", "demo", "t"]
        );
        choices.hidden = [NodeKind::Table, NodeKind::Chat].into();
        assert_eq!(labels(&choices, &prefs), ["#uno", "A", "B", "demo"]);
        choices.project = Some("demo".into());
        assert_eq!(labels(&choices, &prefs), ["#uno", "A", "demo"]);
        // The local graph keeps an unlinked centre even with orphans hidden.
        choices = Choices {
            mode: Mode::Local,
            ..Choices::default()
        };
        assert!(labels(&choices, &prefs).contains(&"Sola".to_string()));
    }

    #[test]
    fn project_options_keep_the_chosen_one() {
        let chosen = "z".to_string();
        assert_eq!(
            project_options(vec!["b".into(), "a".into(), "b".into()], Some(&chosen)),
            ["a", "b", "z"]
        );
    }
}
