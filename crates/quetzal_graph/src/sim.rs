//! Force simulation with the semantics of `d3-force` 3.0.0.

use std::collections::{HashMap, HashSet};

use crate::forces::{apply_collide, apply_links, Lcg, Link, ManyBody, Scratch};
use crate::graph::{EdgeKind, Graph};

/// Node radius in world units: grows with connections, like Obsidian.
pub fn node_radius(degree: usize, size: f32) -> f32 {
    (3.5 + (degree as f32).sqrt() * 1.9) * size
}

/// Physics parameters. The default is the tuning of Kayro's graph view;
/// [`LayoutConfig::d3`] is the plain `d3-force` one.
#[derive(Clone, Copy, Debug)]
pub struct LayoutConfig {
    /// Many-body strength; negative repels.
    pub charge: f32,
    /// Barnes-Hut accuracy; 0 computes every pair.
    pub theta: f32,
    pub distance_min: f32,
    pub distance_max: f32,
    pub link_distance: f32,
    /// Multiplies `link_distance` for [`EdgeKind::Project`] edges.
    pub project_link_factor: f32,
    /// Divided by the smaller degree of the two ends.
    pub link_strength: f32,
    /// Pull of each node towards the origin (d3 `forceX` / `forceY`).
    pub gravity: f32,
    /// Recentres the mean of all nodes on the origin (d3 `forceCenter`).
    pub center: f32,
    pub node_size: f32,
    /// Extra space around each node's radius when resolving collisions.
    pub collide_padding: f32,
    pub collide_strength: f32,
    pub alpha_min: f32,
    pub alpha_decay: f32,
    pub velocity_decay: f32,
    /// Heat given when a node is pinned, and the level held while it stays so.
    pub drag_alpha: f32,
    pub drag_alpha_target: f32,
    /// Heat given when [`Simulation::update_graph`] changes the topology.
    pub update_alpha: f32,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        let alpha_min = 0.001_f32;
        Self {
            charge: -260.0,
            theta: 0.9,
            distance_min: 1.0,
            distance_max: 900.0,
            link_distance: 70.0,
            project_link_factor: 0.8,
            link_strength: 0.7,
            gravity: 0.06,
            center: 0.0,
            node_size: 1.0,
            collide_padding: 3.0,
            collide_strength: 0.7,
            alpha_min,
            alpha_decay: 1.0 - alpha_min.powf(1.0 / 300.0),
            velocity_decay: 0.4,
            drag_alpha: 0.3,
            drag_alpha_target: 0.25,
            update_alpha: 0.6,
        }
    }
}

impl LayoutConfig {
    /// The defaults of `d3-force`, with a centering force.
    pub fn d3() -> Self {
        Self {
            charge: -30.0,
            distance_max: f32::INFINITY,
            link_distance: 30.0,
            project_link_factor: 1.0,
            link_strength: 1.0,
            gravity: 0.0,
            center: 1.0,
            collide_padding: 1.0,
            collide_strength: 1.0,
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: [f32; 2],
    pub max: [f32; 2],
}

/// Layout of one graph. Public indices are those of the [`Graph`] given to
/// [`Simulation::new`] or [`Simulation::update_graph`].
///
/// Internally nodes are kept sorted by id, so that the result does not depend
/// on the order in which the graph was built.
pub struct Simulation {
    config: LayoutConfig,
    alpha: f64,
    /// Graph index to internal slot.
    slot: Vec<usize>,
    ids: Vec<String>,
    /// Where the nodes that left were, so one that comes back does not jump.
    gone: HashMap<String, [f64; 2]>,
    pos: Vec<[f64; 2]>,
    vel: Vec<[f64; 2]>,
    pins: Vec<Option<[f64; 2]>>,
    pinned: usize,
    radii: Vec<f64>,
    collide_radii: Vec<f64>,
    links: Vec<Link>,
    /// Sorted `(slot, slot, kind)`, to detect topology changes.
    topology: Vec<(usize, usize, EdgeKind)>,
    /// Positions in graph order.
    output: Vec<[f32; 2]>,
    rng: Lcg,
    scratch: Scratch,
}

impl Simulation {
    pub fn new(graph: &Graph, config: LayoutConfig) -> Self {
        let mut sim = Self {
            config,
            alpha: 1.0,
            slot: Vec::new(),
            ids: Vec::new(),
            gone: HashMap::new(),
            pos: Vec::new(),
            vel: Vec::new(),
            pins: Vec::new(),
            pinned: 0,
            radii: Vec::new(),
            collide_radii: Vec::new(),
            links: Vec::new(),
            topology: Vec::new(),
            output: Vec::new(),
            rng: Lcg::new(),
            scratch: Scratch::default(),
        };
        sim.load(graph);
        sim
    }

    /// Replaces the graph. Nodes whose id survives keep their position,
    /// velocity and pin; new ones appear next to a surviving neighbour. The
    /// simulation is reheated only if nodes or edges changed.
    pub fn update_graph(&mut self, graph: &Graph) {
        let was_empty = self.ids.is_empty();
        if self.load(graph) {
            self.reheat(if was_empty {
                1.0
            } else {
                self.config.update_alpha
            });
        }
    }

    /// Applies new physics parameters to the current graph, keeping positions and pins.
    /// `graph` must be the one last given to [`Simulation::new`] or
    /// [`Simulation::update_graph`].
    pub fn set_config(&mut self, graph: &Graph, config: LayoutConfig) {
        self.config = config;
        self.load(graph);
        self.reheat(config.update_alpha);
    }

    /// Rebuilds the internal state; returns whether the topology changed.
    fn load(&mut self, graph: &Graph) -> bool {
        let nodes = graph.nodes();
        let count = nodes.len();
        let mut order: Vec<usize> = (0..count).collect();
        order.sort_unstable_by(|&a, &b| nodes[a].id.cmp(&nodes[b].id));
        let mut slot = vec![0; count];
        for (internal, &index) in order.iter().enumerate() {
            slot[index] = internal;
        }
        let previous: HashMap<&str, usize> = self
            .ids
            .iter()
            .enumerate()
            .map(|(i, id)| (id.as_str(), i))
            .collect();

        let mut pos = Vec::with_capacity(count);
        let mut vel = Vec::with_capacity(count);
        let mut pins = Vec::with_capacity(count);
        for (internal, &index) in order.iter().enumerate() {
            if let Some(&old) = previous.get(nodes[index].id.as_str()) {
                pos.push(self.pos[old]);
                vel.push(self.vel[old]);
                pins.push(self.pins[old]);
                continue;
            }
            if let Some(was) = self.gone.remove(&nodes[index].id) {
                pos.push(was);
                vel.push([0.0; 2]);
                pins.push(None);
                continue;
            }
            let anchor = graph
                .neighbors(index)
                .iter()
                .find_map(|&n| previous.get(nodes[n].id.as_str()))
                .map(|&old| self.pos[old]);
            // d3's phyllotaxis spiral; next to a neighbour, a small circle.
            let angle_step = std::f64::consts::PI * (3.0 - 5.0_f64.sqrt());
            let (center, radius, turn) = match anchor {
                Some(anchor) => (anchor, 12.0, index),
                None => {
                    let turn = if previous.is_empty() { internal } else { index };
                    ([0.0; 2], 10.0 * (0.5 + turn as f64).sqrt(), turn)
                }
            };
            let angle = turn as f64 * angle_step;
            pos.push([
                center[0] + radius * angle.cos(),
                center[1] + radius * angle.sin(),
            ]);
            vel.push([0.0; 2]);
            pins.push(None);
        }

        let kept: HashSet<&str> = nodes.iter().map(|n| n.id.as_str()).collect();
        for (id, &was) in self.ids.iter().zip(&self.pos) {
            if !kept.contains(id.as_str()) {
                self.gone.insert(id.clone(), was);
            }
        }

        let mut topology: Vec<_> = graph
            .edges()
            .iter()
            .map(|e| {
                let (a, b) = (slot[e.source], slot[e.target]);
                (a.min(b), a.max(b), e.kind)
            })
            .collect();
        topology.sort_unstable();
        let mut degree = vec![0_usize; count];
        for &(a, b, _) in &topology {
            degree[a] += 1;
            degree[b] += 1;
        }
        let links = topology
            .iter()
            .map(|&(source, target, kind)| {
                let factor = if kind == EdgeKind::Project {
                    self.config.project_link_factor
                } else {
                    1.0
                };
                Link {
                    source,
                    target,
                    distance: f64::from(self.config.link_distance * factor),
                    strength: f64::from(self.config.link_strength)
                        / degree[source].min(degree[target]) as f64,
                    bias: degree[source] as f64 / (degree[source] + degree[target]) as f64,
                }
            })
            .collect();

        let ids: Vec<String> = order.iter().map(|&i| nodes[i].id.clone()).collect();
        let changed = ids != self.ids || topology != self.topology;
        self.radii = degree
            .iter()
            .map(|&d| f64::from(node_radius(d, self.config.node_size)))
            .collect();
        let padding = f64::from(self.config.collide_padding);
        self.collide_radii = self.radii.iter().map(|r| r + padding).collect();
        self.pinned = pins.iter().flatten().count();
        (self.slot, self.ids, self.pos, self.vel, self.pins) = (slot, ids, pos, vel, pins);
        (self.links, self.topology) = (links, topology);
        self.publish();
        changed
    }

    /// Whether another frame is needed: still warm, or a node is pinned.
    pub fn is_active(&self) -> bool {
        !self.pos.is_empty() && (self.pinned > 0 || self.alpha >= f64::from(self.config.alpha_min))
    }

    /// Advances one step. Returns `false` once the caller can stop requesting
    /// frames; a tick on an inactive simulation does nothing.
    pub fn tick(&mut self) -> bool {
        if !self.is_active() {
            return false;
        }
        let config = self.config;
        let target = if self.pinned > 0 {
            f64::from(config.drag_alpha_target)
        } else {
            0.0
        };
        self.alpha += (target - self.alpha) * f64::from(config.alpha_decay);

        apply_links(
            &self.links,
            &self.pos,
            &mut self.vel,
            self.alpha,
            &mut self.rng,
        );
        ManyBody {
            strength: f64::from(config.charge),
            theta: f64::from(config.theta),
            distance_min: f64::from(config.distance_min),
            distance_max: f64::from(config.distance_max),
        }
        .apply(
            &self.pos,
            &mut self.vel,
            self.alpha,
            &mut self.rng,
            &mut self.scratch,
        );
        let gravity = f64::from(config.gravity) * self.alpha;
        for (p, v) in self.pos.iter().zip(&mut self.vel) {
            v[0] -= p[0] * gravity;
            v[1] -= p[1] * gravity;
        }
        apply_collide(
            &self.collide_radii,
            f64::from(config.collide_strength),
            &self.pos,
            &mut self.vel,
            &mut self.rng,
            &mut self.scratch,
        );
        self.recenter();

        let keep = 1.0 - f64::from(config.velocity_decay);
        for ((p, v), pin) in self.pos.iter_mut().zip(&mut self.vel).zip(&self.pins) {
            if let Some(pin) = pin {
                *p = *pin;
                *v = [0.0; 2];
            } else {
                *v = [v[0] * keep, v[1] * keep];
                *p = [p[0] + v[0], p[1] + v[1]];
            }
        }
        self.publish();
        self.is_active()
    }

    fn recenter(&mut self) {
        let strength = f64::from(self.config.center);
        if strength == 0.0 {
            return;
        }
        let sum = self
            .pos
            .iter()
            .fold([0.0; 2], |s, p| [s[0] + p[0], s[1] + p[1]]);
        let scale = strength / self.pos.len() as f64;
        for p in &mut self.pos {
            p[0] -= sum[0] * scale;
            p[1] -= sum[1] * scale;
        }
    }

    fn publish(&mut self) {
        self.output.clear();
        self.output.extend(self.slot.iter().map(|&i| {
            let [x, y] = self.pos[i];
            [x as f32, y as f32]
        }));
    }

    /// Ticks until inactive or `max_ticks`, for reduced motion. A pinned node
    /// keeps the simulation active, so the limit always applies then.
    pub fn settle(&mut self, max_ticks: usize) {
        for _ in 0..max_ticks {
            if !self.tick() {
                break;
            }
        }
    }

    pub fn alpha(&self) -> f32 {
        self.alpha as f32
    }

    /// Raises the heat to at least `alpha`.
    pub fn reheat(&mut self, alpha: f32) {
        self.alpha = self.alpha.max(f64::from(alpha));
    }

    /// Holds a node at a point (d3 `fx` / `fy`), as while dragging it. Unknown
    /// indices and non-finite points are ignored.
    pub fn pin(&mut self, index: usize, x: f32, y: f32) {
        let Some(&i) = self.slot.get(index) else {
            return;
        };
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        if self.pins[i].is_none() {
            self.pinned += 1;
            self.reheat(self.config.drag_alpha);
        }
        let point = [f64::from(x), f64::from(y)];
        self.pins[i] = Some(point);
        self.pos[i] = point;
        self.vel[i] = [0.0; 2];
        self.output[index] = [x, y];
    }

    pub fn unpin(&mut self, index: usize) {
        if let Some(&i) = self.slot.get(index) {
            if self.pins[i].take().is_some() {
                self.pinned -= 1;
            }
        }
    }

    /// Node positions, in graph order.
    pub fn positions(&self) -> &[[f32; 2]] {
        &self.output
    }

    /// Drawing radius of a node; 0 for an unknown index.
    pub fn radius(&self, index: usize) -> f32 {
        self.slot.get(index).map_or(0.0, |&i| self.radii[i] as f32)
    }

    /// Box around the node centers; `None` for an empty graph.
    pub fn bounds(&self) -> Option<Bounds> {
        let first = *self.output.first()?;
        let start = Bounds {
            min: first,
            max: first,
        };
        Some(self.output.iter().fold(start, |b, p| Bounds {
            min: [b.min[0].min(p[0]), b.min[1].min(p[1])],
            max: [b.max[0].max(p[0]), b.max[1].max(p[1])],
        }))
    }

    /// The node whose center is closest to the point, within `max_dist`.
    pub fn nearest(&self, x: f32, y: f32, max_dist: f32) -> Option<usize> {
        self.output
            .iter()
            .map(|p| (p[0] - x).hypot(p[1] - y))
            .enumerate()
            .filter(|&(_, distance)| distance <= max_dist)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(index, _)| index)
    }
}
