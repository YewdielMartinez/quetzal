//! One frame of the graph: [`prepare`] culls and places (pure), [`draw`] paints it.

use gpui::{
    fill, point, px, quad, size, App, BorderStyle, Bounds, Hsla, PathBuilder, Pixels, SharedString,
    TextRun, Window,
};
use mk_theme::Theme;
use quetzal_graph::view::{label_opacity, Camera};
use quetzal_graph::{Graph, NodeKind};

use super::model::to_screen;
use crate::icons::{self, AppIcon};

/// Zoom at which the labels of small nodes are fully visible.
const TEXT_FADE: f32 = 1.0;
const MAX_LABELS: usize = 250;
const MAX_LABEL_CHARS: usize = 36;
/// Below this a label is not drawn at all.
const MIN_FADE: f32 = 0.15;
/// Segments per path: the tessellator indexes vertices with 16 bits.
const SEGMENTS_PER_PATH: usize = 4000;

pub struct Input<'a> {
    pub graph: &'a Graph,
    pub positions: &'a [[f32; 2]],
    /// World radius of each node.
    pub radii: &'a [f32],
    pub camera: Camera,
    /// Canvas size in pixels.
    pub size: [f32; 2],
    pub hover: Option<usize>,
    pub current: Option<usize>,
    pub label_size: f32,
}

pub struct Dot {
    pub node: usize,
    pub center: [f32; 2],
    pub radius: f32,
    pub dim: bool,
}

pub struct Label {
    pub node: usize,
    /// Centre of the top edge of the text.
    pub at: [f32; 2],
    pub alpha: f32,
    pub text: SharedString,
}

/// Screen coordinates relative to the canvas, already culled.
#[derive(Default)]
pub struct Scene {
    pub edges: Vec<[[f32; 2]; 2]>,
    /// Edges of the hovered node.
    pub lit: Vec<[[f32; 2]; 2]>,
    pub dimmed: bool,
    pub dots: Vec<Dot>,
    pub labels: Vec<Label>,
    pub current: Option<usize>,
    pub hover: Option<usize>,
}

fn label_text(label: &str) -> SharedString {
    match label.char_indices().nth(MAX_LABEL_CHARS) {
        Some((end, _)) => format!("{}…", &label[..end]).into(),
        None => label.to_string().into(),
    }
}

pub fn prepare(input: &Input) -> Scene {
    let Input {
        graph,
        positions,
        radii,
        camera,
        size,
        hover,
        current,
        label_size,
    } = *input;
    let count = graph.nodes().len();
    if positions.len() != count || radii.len() != count {
        return Scene::default();
    }
    let screen: Vec<[f32; 2]> = positions
        .iter()
        .map(|&p| to_screen(camera, size, p))
        .collect();
    let mut near = vec![hover.is_none(); count];
    if let Some(h) = hover.filter(|&h| h < count) {
        near[h] = true;
        for &n in graph.neighbors(h) {
            near[n] = true;
        }
    }
    let mut scene = Scene {
        dimmed: hover.is_some(),
        current,
        hover,
        ..Scene::default()
    };
    for edge in graph.edges() {
        let (a, b) = (screen[edge.source], screen[edge.target]);
        // Both ends beyond the same side: nothing of the line is visible.
        let outside =
            (0..2).any(|i| (a[i] < 0.0 && b[i] < 0.0) || (a[i] > size[i] && b[i] > size[i]));
        if outside {
            continue;
        }
        if hover.is_some_and(|h| h == edge.source || h == edge.target) {
            scene.lit.push([a, b]);
        } else {
            scene.edges.push([a, b]);
        }
    }
    // `(rank, degree, node, alpha)`; rank 2 is always drawn.
    let mut candidates = Vec::new();
    for (node, &center) in screen.iter().enumerate() {
        let radius = (radii[node] * camera.k).max(1.0);
        let margin = radius + 4.0;
        if (0..2).any(|i| center[i] < -margin || center[i] > size[i] + margin) {
            continue;
        }
        scene.dots.push(Dot {
            node,
            center,
            radius,
            dim: !near[node],
        });
        let forced = hover == Some(node) || (hover.is_none() && current == Some(node));
        let fade = label_opacity(camera.k, TEXT_FADE, radii[node]);
        let (rank, alpha) = if forced {
            (2, 1.0)
        } else if !near[node] {
            // Away from the hovered node, names would only be noise.
            continue;
        } else if hover.is_some() {
            (1, 0.9)
        } else if fade > MIN_FADE {
            // Fading in, a name is still readable.
            (0, 0.4 + 0.6 * fade)
        } else {
            continue;
        };
        candidates.push((rank, graph.degree(node), node, alpha));
    }
    candidates.sort_unstable_by(|a, b| (b.0, b.1, a.2).cmp(&(a.0, a.1, b.2)));
    let height = label_size * 1.35;
    let mut taken: Vec<[f32; 4]> = Vec::new();
    for (rank, _, node, alpha) in candidates {
        if scene.labels.len() >= MAX_LABELS {
            break;
        }
        let center = screen[node];
        let at = [
            center[0],
            center[1] + (radii[node] * camera.k).max(1.0) + 3.0,
        ];
        let text = label_text(&graph.nodes()[node].label);
        // An estimate is enough to keep labels from piling up.
        let half = text.chars().count() as f32 * label_size * 0.27;
        let area = [at[0] - half, at[1], at[0] + half, at[1] + height];
        let clash = taken
            .iter()
            .any(|t| area[0] < t[2] && t[0] < area[2] && area[1] < t[3] && t[1] < area[3]);
        if clash && rank < 2 {
            continue;
        }
        taken.push(area);
        scene.labels.push(Label {
            node,
            at,
            alpha,
            text,
        });
    }
    scene
}

/// Half way round the colour wheel between two, the short way.
fn mix(a: Hsla, b: Hsla) -> Hsla {
    let mut turn = b.h - a.h;
    if turn.abs() > 0.5 {
        turn -= turn.signum();
    }
    Hsla {
        h: (a.h + turn / 2.0).rem_euclid(1.0),
        s: (a.s + b.s) / 2.0,
        l: (a.l + b.l) / 2.0,
        a: 1.0,
    }
}

/// A board is a rounded square with its icon, never smaller than this.
const BOARD_MIN_RADIUS: f32 = 7.0;

/// The colour of a kind of node; the legend shows the same ones.
pub fn kind_color(theme: &Theme, kind: NodeKind, highlight_memory: bool) -> Hsla {
    let c = theme.colors;
    match kind {
        NodeKind::Note => c.muted.into(),
        // The same gold as in the file tree.
        NodeKind::Memory if highlight_memory => c.warning.into(),
        NodeKind::Memory => c.muted.into(),
        NodeKind::Project => c.text.into(),
        NodeKind::Table => c.info.into(),
        NodeKind::Chat => c.success.into(),
        NodeKind::Tag => c.outline.into(),
        NodeKind::Attachment => Hsla::from(c.muted).alpha(0.45),
        NodeKind::Task => c.error.into(),
        NodeKind::Plan => c.accent.into(),
        NodeKind::Document => Hsla::from(c.text).alpha(0.55),
        // Between the accent of plans and the blue of tables, so it is neither.
        NodeKind::Board => mix(c.info.into(), c.error.into()),
    }
}

/// Builds the strokes of many segments, a few thousand per path.
pub fn strokes(
    segments: &[[[f32; 2]; 2]],
    width: f32,
    origin: [f32; 2],
) -> Vec<gpui::Path<Pixels>> {
    let at = |p: [f32; 2]| point(px(origin[0] + p[0]), px(origin[1] + p[1]));
    segments
        .chunks(SEGMENTS_PER_PATH)
        .filter_map(|chunk| {
            let mut path = PathBuilder::stroke(px(width));
            for [a, b] in chunk {
                path.move_to(at(*a));
                path.line_to(at(*b));
            }
            path.build().ok()
        })
        .collect()
}

pub struct Style {
    pub theme: Theme,
    pub highlight_memory: bool,
    pub label_size: f32,
}

fn circle(bounds: Bounds<Pixels>, center: [f32; 2], radius: f32) -> Bounds<Pixels> {
    Bounds::new(
        point(
            bounds.origin.x + px(center[0] - radius),
            bounds.origin.y + px(center[1] - radius),
        ),
        size(px(radius * 2.0), px(radius * 2.0)),
    )
}

pub fn draw(
    scene: &Scene,
    graph: &Graph,
    style: &Style,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let c = style.theme.colors;
    let origin = [f32::from(bounds.origin.x), f32::from(bounds.origin.y)];
    let line: Hsla = c.outline.into();
    // Thousands of lines on top of each other need to be fainter to stay readable.
    let density = (600.0 / graph.edges().len().max(1) as f32)
        .powf(0.35)
        .clamp(0.35, 1.0);
    let rest = line.alpha(if scene.dimmed { 0.1 } else { 0.38 } * density);
    for path in strokes(&scene.edges, 1.0, origin) {
        window.paint_path(path, rest);
    }
    for path in strokes(&scene.lit, 1.4, origin) {
        window.paint_path(path, Hsla::from(c.accent).alpha(0.85));
    }
    let background: Hsla = c.surface_1.into();
    for dot in &scene.dots {
        let Some(node) = graph.nodes().get(dot.node) else {
            continue;
        };
        let current = scene.current == Some(dot.node);
        let mut color = if current {
            c.accent.into()
        } else {
            kind_color(&style.theme, node.kind, style.highlight_memory)
        };
        if dot.dim {
            // Blended, not transparent, so edges do not show through.
            color = background.blend(color.alpha(0.22));
        }
        if current || scene.hover == Some(dot.node) {
            let ring = dot.radius + 3.5;
            window.paint_quad(quad(
                circle(bounds, dot.center, ring),
                px(ring),
                gpui::transparent_black(),
                px(1.5),
                Hsla::from(c.accent).alpha(if current { 0.9 } else { 0.55 }),
                BorderStyle::Solid,
            ));
        }
        if node.kind == NodeKind::Board {
            let radius = dot.radius.max(BOARD_MIN_RADIUS);
            let square = circle(bounds, dot.center, radius);
            window.paint_quad(fill(square, color).corner_radii(px(radius * 0.35)));
            let glyph = circle(bounds, dot.center, radius * 0.72);
            let identity = gpui::TransformationMatrix::unit();
            let path = icons::path(AppIcon::Canvas);
            // An icon that cannot be drawn leaves the square.
            let _ = window.paint_svg(glyph, path, identity, background, cx);
            continue;
        }
        let disc = circle(bounds, dot.center, dot.radius);
        window.paint_quad(if node.kind == NodeKind::Project && !current {
            // Projects are rings, to tell them from large notes.
            let width = px((dot.radius * 0.34).clamp(1.0, 4.0));
            quad(
                disc,
                px(dot.radius),
                background,
                width,
                color,
                BorderStyle::Solid,
            )
        } else {
            fill(disc, color).corner_radii(px(dot.radius))
        });
    }
    let font = gpui::font(style.theme.typography.ui_family);
    let font_size = px(style.label_size);
    let height = px(style.label_size * 1.35);
    for label in &scene.labels {
        let strong = scene.hover == Some(label.node) || scene.current == Some(label.node);
        let color: Hsla = if strong {
            c.text.into()
        } else {
            c.muted.into()
        };
        let run = TextRun {
            len: label.text.len(),
            font: font.clone(),
            color: color.alpha(label.alpha),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let shaped = window
            .text_system()
            .shape_line(label.text.clone(), font_size, &[run], None);
        let at = point(
            bounds.origin.x + px(label.at[0]) - shaped.width / 2.0,
            bounds.origin.y + px(label.at[1]),
        );
        // A label that cannot be drawn is left out.
        let _ = shaped.paint(at, height, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quetzal_graph::{EdgeKind, LayoutConfig, Node, Simulation};
    use std::time::Instant;

    /// `nodes` notes linked as a tree plus extra edges up to 1.5 per node.
    fn synthetic(nodes: usize) -> Graph {
        let mut graph = Graph::default();
        for i in 0..nodes {
            graph.add_node(Node {
                id: format!("n{i:05}"),
                kind: NodeKind::ALL[i % NodeKind::ALL.len()],
                label: format!("Nota de ejemplo {i}"),
                project: None,
            });
        }
        for i in 1..nodes {
            graph.add_edge(i, (i * 7919) % i, EdgeKind::Link);
            if i % 2 == 0 {
                graph.add_edge(i, (i * 31 + 17) % nodes, EdgeKind::Link);
            }
        }
        graph
    }

    fn input<'a>(
        graph: &'a Graph,
        positions: &'a [[f32; 2]],
        radii: &'a [f32],
        k: f32,
    ) -> Input<'a> {
        Input {
            graph,
            positions,
            radii,
            camera: Camera { x: 0.0, y: 0.0, k },
            size: [200.0, 200.0],
            hover: None,
            current: Some(0),
            label_size: 12.0,
        }
    }

    #[test]
    fn culls_offscreen_dims_and_fades_labels() {
        let mut graph = synthetic(4);
        graph.add_node(Node {
            id: "z".into(),
            kind: NodeKind::Note,
            label: "x".repeat(80),
            project: None,
        });
        let positions = [
            [0.0, 0.0],
            [0.0, -40.0],
            [0.0, 40.0],
            [900.0, 900.0],
            [950.0, 900.0],
        ];
        let radii = [5.0; 5];
        let far = prepare(&input(&graph, &positions, &radii, 0.05));
        assert_eq!(far.dots.len(), 5);
        // Only the current note keeps its name when zoomed out.
        assert_eq!(far.labels.len(), 1);
        let near = prepare(&input(&graph, &positions, &radii, 1.5));
        assert_eq!(near.dots.len(), 3);
        assert_eq!(near.labels.len(), 3);
        assert!(label_text(&"ñ".repeat(80)).chars().count() == MAX_LABEL_CHARS + 1);
        let hovered = prepare(&Input {
            hover: Some(1),
            ..input(&graph, &positions, &radii, 1.0)
        });
        assert!(hovered.dimmed && !hovered.lit.is_empty());
        for dot in &hovered.dots {
            let near = dot.node == 1 || graph.neighbors(1).contains(&dot.node);
            assert_eq!(dot.dim, !near, "node {}", dot.node);
        }
        // A stale position list draws nothing instead of failing.
        assert!(prepare(&input(&graph, &positions[..2], &radii, 1.0))
            .dots
            .is_empty());
    }

    /// `cargo test --release -p quetzal_app -- --ignored --nocapture`
    #[test]
    #[ignore = "timing"]
    fn bench_two_thousand_nodes() {
        let graph = synthetic(2000);
        let mut sim = Simulation::new(&graph, LayoutConfig::default());
        let start = Instant::now();
        let mut ticks = 0;
        while sim.tick() {
            ticks += 1;
        }
        let tick = start.elapsed() / ticks;
        println!("settle: {ticks} ticks, {tick:?} each");
        let radii: Vec<f32> = (0..2000).map(|i| sim.radius(i)).collect();
        let size = [1200.0, 800.0];
        let points = sim.positions();
        let fit = quetzal_graph::view::fit_camera(points, size[0], size[1], 40.0).unwrap();
        for (name, k, hover) in [
            ("fit", fit.k, None),
            ("zoom 1.5", 1.5, None),
            ("hover", fit.k, Some(0)),
        ] {
            const ROUNDS: u32 = 100;
            let camera = Camera { k, x: 0.0, y: 0.0 };
            let make = || {
                prepare(&Input {
                    camera,
                    size,
                    hover,
                    ..input(&graph, points, &radii, k)
                })
            };
            let start = Instant::now();
            for _ in 0..ROUNDS {
                std::hint::black_box(make());
            }
            let prep = start.elapsed() / ROUNDS;
            let scene = make();
            let start = Instant::now();
            for _ in 0..ROUNDS {
                std::hint::black_box(strokes(&scene.edges, 1.0, [0.0, 0.0]));
            }
            let lines = start.elapsed() / ROUNDS;
            println!(
                "{name} (k={k:.2}): prepare {prep:?}, strokes {lines:?}; {} dots, {} edges, {} labels",
                scene.dots.len(),
                scene.edges.len() + scene.lit.len(),
                scene.labels.len()
            );
        }
    }
}
