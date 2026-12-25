//! The graph view: its own entity, so the simulation and camera outlive the screen they are on.
//!
//! Frames are requested only while the layout or the camera is moving; a settled graph costs
//! nothing. The index is read off the UI thread.

mod input;
pub mod model;
pub mod paint;
mod view;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{AppContext as _, Context, Entity, EventEmitter, Subscription, Task, Window};
use mk_theme::Theme;
use mk_ui::motion::reduced_motion;
use mk_ui::{Select, SelectEvent, SelectOption, TextField, TextFieldEvent};
use quetzal_graph::view::{approach, fit_camera, Camera};
use quetzal_graph::{Graph, NodeKind, Simulation};

use crate::service::{self, Shared};
use crate::settings::GraphPrefs;
pub use model::Pref;
use model::{Choices, Mode};

/// Pause after a change on disk before the graph is read again.
const REBUILD_DELAY: Duration = Duration::from_millis(150);
/// With reduced motion, the time per frame spent settling out of sight.
const SETTLE_BUDGET: Duration = Duration::from_millis(12);
/// Movement under this is a click, not a drag.
const DRAG_PX: f32 = 3.0;
const FIT_PADDING: f32 = 64.0;
/// Fraction of the way the camera moves to its target each frame.
const GLIDE: f32 = 0.18;

/// What the view asks of the app.
pub enum GraphEvent {
    /// A note, by node id.
    OpenNote(String),
    /// A `dronte://` or `selachi://` node.
    OpenUri(String),
    /// A whiteboard, by node id and the path of its file.
    OpenBoard(String, PathBuf),
    /// A switch of the toolbar that is a setting.
    Toggle(Pref),
}

/// One mode's graph and layout. Global and local keep their own, so switching back does not
/// shuffle the nodes.
#[derive(Default)]
struct Layout {
    graph: Arc<Graph>,
    sim: Option<Simulation>,
    /// The positions on screen.
    shown: Vec<[f32; 2]>,
    radii: Vec<f32>,
}

struct Press {
    /// The node under the pointer; `None` pans.
    node: Option<String>,
    start: [f32; 2],
    last: [f32; 2],
    /// From the pointer to the node's centre, in world units.
    grab: [f32; 2],
    moved: bool,
    clicks: usize,
}

/// What the index is asked for; a change means reading it again.
type Query = (std::collections::HashSet<NodeKind>, Option<String>, bool);

pub struct GraphView {
    theme: Theme,
    shared: Option<Shared>,
    prefs: GraphPrefs,
    highlight_memory: bool,
    /// Node id of the open note.
    current: Option<String>,
    choices: Choices,
    /// What the index last gave.
    base: Arc<Graph>,
    loaded: bool,
    /// The vault changed since the last read.
    stale: bool,
    requested: Option<Query>,
    rebuild: Option<Task<()>>,
    global: Layout,
    local: Layout,
    camera: Camera,
    /// The camera follows the graph until the user pans, zooms or drags.
    auto_fit: bool,
    /// Move there at once instead of gliding.
    jump: bool,
    /// Canvas origin and size, known once painted.
    origin: [f32; 2],
    size: [f32; 2],
    hover: Option<usize>,
    press: Option<Press>,
    search: Entity<TextField>,
    project: Entity<Select>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<GraphEvent> for GraphView {}

impl GraphView {
    pub fn new(theme: Theme, prefs: GraphPrefs, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| {
            TextField::new(theme, cx)
                .placeholder("Filtrar nodos")
                .bare()
        });
        let project = cx.new(|cx| {
            Select::new("graph-project", theme, cx)
                .options([SelectOption::new("", "Todos los proyectos")])
                .with_value("")
                .width(176.0)
        });
        let subscriptions = vec![
            cx.subscribe(&search, |view, field, event, cx| {
                if matches!(event, TextFieldEvent::Changed) {
                    view.choices.search = field.read(cx).text().to_string();
                    view.changed(cx);
                }
            }),
            cx.subscribe(&project, |view, select, event, cx| {
                let SelectEvent::Changed(_) = event;
                view.choices.project = select
                    .read(cx)
                    .value()
                    .filter(|v| !v.is_empty())
                    .map(ToString::to_string);
                view.changed(cx);
            }),
        ];
        Self {
            theme,
            shared: None,
            prefs,
            highlight_memory: true,
            current: None,
            choices: Choices::default(),
            base: Arc::default(),
            loaded: false,
            stale: false,
            requested: None,
            rebuild: None,
            global: Layout::default(),
            local: Layout::default(),
            camera: Camera {
                x: 0.0,
                y: 0.0,
                k: 1.0,
            },
            auto_fit: true,
            jump: true,
            origin: [0.0; 2],
            size: [0.0; 2],
            hover: None,
            press: None,
            search,
            project,
            _subscriptions: subscriptions,
        }
    }

    pub fn set_theme(&mut self, theme: Theme, cx: &mut Context<Self>) {
        self.theme = theme;
        self.search.update(cx, |f, cx| f.set_theme(theme, cx));
        self.project.update(cx, |s, cx| s.set_theme(theme, cx));
        cx.notify();
    }

    /// The vault's content changed, or another vault was opened. Nothing is read until the view
    /// is on screen.
    pub fn invalidate(&mut self, shared: Shared, cx: &mut Context<Self>) {
        if !self
            .shared
            .as_ref()
            .is_some_and(|old| Arc::ptr_eq(old, &shared))
        {
            self.global = Layout::default();
            self.local = Layout::default();
            self.base = Arc::default();
            self.loaded = false;
            self.requested = None;
            self.choices.project = None;
            self.choices.focus = None;
            self.auto_fit = true;
            self.jump = true;
        }
        self.shared = Some(shared);
        self.stale = true;
        cx.notify();
    }

    /// Called by the app before drawing the view, with what it may have changed.
    pub fn sync(
        &mut self,
        prefs: &GraphPrefs,
        highlight_memory: bool,
        current: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.highlight_memory = highlight_memory;
        if &self.prefs != prefs {
            let physics = (prefs.repulsion, prefs.link_distance)
                != (self.prefs.repulsion, self.prefs.link_distance);
            self.prefs = prefs.clone();
            if physics {
                for layout in [&mut self.global, &mut self.local] {
                    if let Some(sim) = &mut layout.sim {
                        sim.set_config(&layout.graph, self.prefs.layout_config());
                    }
                }
            }
        }
        if self.current != current {
            self.current = current;
            self.choices.focus = None;
            if self.choices.mode == Mode::Local {
                self.auto_fit = true;
                self.rederive();
            }
        }
        if self.stale || self.requested.as_ref() != Some(&self.query()) {
            // Changes on disk come in bursts; a new filter is wanted now.
            let delay = if self.stale && self.loaded {
                REBUILD_DELAY
            } else {
                Duration::ZERO
            };
            self.read_index(delay, cx);
        }
    }

    /// The view left the screen: nothing stays held or pending.
    pub fn release(&mut self) {
        if let Some(Press { node: Some(id), .. }) = self.press.take() {
            self.unpin(&id);
        }
        self.hover = None;
    }

    fn query(&self) -> Query {
        let filter = self.choices.vault_filter(&self.prefs);
        (filter.kinds, filter.project, filter.hide_orphans)
    }

    fn read_index(&mut self, delay: Duration, cx: &mut Context<Self>) {
        let Some(shared) = self.shared.clone() else {
            return;
        };
        self.stale = false;
        self.requested = Some(self.query());
        let filter = self.choices.vault_filter(&self.prefs);
        // Replacing the task drops a read that is already out of date.
        self.rebuild = Some(cx.spawn(async move |this, cx| {
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            let read = cx.background_spawn(async move {
                let vault = service::read(&shared);
                (vault.to_graph_with_boards(&filter), vault.projects())
            });
            let (graph, projects) = read.await;
            // A failed update means the window is gone.
            let _ = this.update(cx, |view, cx| view.apply(graph, projects, cx));
        }));
    }

    fn apply(&mut self, graph: Graph, projects: Vec<String>, cx: &mut Context<Self>) {
        self.base = Arc::new(graph);
        self.loaded = true;
        let chosen = self.choices.project.clone();
        let options = std::iter::once(SelectOption::new("", "Todos los proyectos"))
            .chain(
                model::project_options(projects, chosen.as_ref())
                    .into_iter()
                    .map(|p| SelectOption::new(p.clone(), p)),
            )
            .collect::<Vec<_>>();
        self.project.update(cx, |select, cx| {
            select.set_options(options, cx);
            select.select_value(chosen.as_deref().unwrap_or(""), cx);
        });
        self.rederive();
        cx.notify();
    }

    fn layout(&self) -> &Layout {
        match self.choices.mode {
            Mode::Global => &self.global,
            Mode::Local => &self.local,
        }
    }

    fn layout_mut(&mut self) -> &mut Layout {
        match self.choices.mode {
            Mode::Global => &mut self.global,
            Mode::Local => &mut self.local,
        }
    }

    /// Applies the choices that do not need the index again.
    fn rederive(&mut self) {
        if !self.loaded {
            return;
        }
        let graph = self.choices.derive(&self.base, self.current.as_deref());
        let config = self.prefs.layout_config();
        let layout = self.layout_mut();
        let sim = match &mut layout.sim {
            Some(sim) => {
                sim.update_graph(&graph);
                sim
            }
            none => none.insert(Simulation::new(&graph, config)),
        };
        layout.radii = (0..graph.nodes().len()).map(|i| sim.radius(i)).collect();
        // Positions of another node set would put names on the wrong dots.
        if !reduced_motion() || !sim.is_active() {
            layout.shown = sim.positions().to_vec();
        } else if layout.graph.nodes() != graph.nodes() {
            layout.shown.clear();
        }
        layout.graph = Arc::new(graph);
        self.hover = None;
    }

    /// A toolbar choice changed.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.auto_fit = true;
        if self.requested.as_ref() != Some(&self.query()) {
            self.read_index(Duration::ZERO, cx);
        }
        self.rederive();
        cx.notify();
    }

    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.choices.mode = mode;
        self.choices.focus = None;
        self.changed(cx);
    }

    /// The local graph around `id`.
    pub fn focus_node(&mut self, id: String, cx: &mut Context<Self>) {
        self.choices.mode = Mode::Local;
        self.choices.focus = Some(id);
        self.changed(cx);
    }

    fn refit(&mut self, cx: &mut Context<Self>) {
        self.auto_fit = true;
        cx.notify();
    }

    /// One step of the layout, asking for the next frame only while it moves.
    fn step(&mut self, window: &mut Window) {
        let dragging = matches!(&self.press, Some(p) if p.moved && p.node.is_some());
        let layout = self.layout_mut();
        let Some(sim) = &mut layout.sim else {
            return;
        };
        if !sim.is_active() {
            return;
        }
        let out_of_sight = reduced_motion() && !dragging;
        if out_of_sight {
            let start = Instant::now();
            while sim.tick() && start.elapsed() < SETTLE_BUDGET {}
        } else {
            sim.tick();
        }
        if !out_of_sight || !sim.is_active() {
            layout.shown.clear();
            layout.shown.extend_from_slice(sim.positions());
        }
        window.request_animation_frame();
    }

    /// Lays the camera and prepares the frame, once the canvas has a size.
    fn frame(&mut self, origin: [f32; 2], size: [f32; 2], window: &mut Window) -> paint::Scene {
        (self.origin, self.size) = (origin, size);
        let layout = match self.choices.mode {
            Mode::Global => &self.global,
            Mode::Local => &self.local,
        };
        let target = self
            .auto_fit
            .then(|| fit_camera(&layout.shown, size[0], size[1], FIT_PADDING))
            .flatten();
        if let Some(target) = target {
            if self.jump || reduced_motion() {
                self.camera = target;
                self.jump = false;
            } else if self.camera != target {
                self.camera = Camera {
                    x: approach(self.camera.x, target.x, GLIDE),
                    y: approach(self.camera.y, target.y, GLIDE),
                    k: approach(self.camera.k, target.k, GLIDE),
                };
                if self.camera != target {
                    window.request_animation_frame();
                }
            }
        }
        let current = self
            .current
            .as_deref()
            .and_then(|id| layout.graph.index_of(id));
        paint::prepare(&paint::Input {
            graph: &layout.graph,
            positions: &layout.shown,
            radii: &layout.radii,
            camera: self.camera,
            size,
            hover: self.hover,
            current,
            label_size: self.prefs.label_size as f32,
        })
    }
}
