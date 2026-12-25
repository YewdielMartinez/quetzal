#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use std::collections::HashMap;
use std::time::Instant;

use common::{node, notes, random_graph};
use quetzal_graph::{EdgeKind, Graph, LayoutConfig, NodeKind, Simulation};

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn all_finite(sim: &Simulation) -> bool {
    sim.positions().iter().flatten().all(|v| v.is_finite())
}

fn run(sim: &mut Simulation) -> usize {
    let mut ticks = 1;
    while sim.tick() {
        ticks += 1;
        assert!(ticks < 10_000, "simulation never stops");
    }
    ticks
}

fn by_id(graph: &Graph, sim: &Simulation) -> HashMap<String, [f32; 2]> {
    graph
        .nodes()
        .iter()
        .zip(sim.positions())
        .map(|(n, p)| (n.id.clone(), *p))
        .collect()
}

#[test]
fn same_input_gives_same_positions() {
    let graph = random_graph(120, 240);
    let mut a = Simulation::new(&graph, LayoutConfig::default());
    let mut b = Simulation::new(&graph, LayoutConfig::default());
    run(&mut a);
    run(&mut b);
    assert_eq!(a.positions(), b.positions());
}

/// Port of Kayro's "deterministic when node and edge ordering changes".
#[test]
fn positions_do_not_depend_on_insertion_order() {
    let edges = [("a", "c"), ("b", "d"), ("a", "d")];
    let forward = notes(&["c", "a", "b", "d"], &edges);
    let mut reversed = edges;
    reversed.reverse();
    let backward = notes(&["d", "b", "a", "c"], &reversed);
    let mut a = Simulation::new(&forward, LayoutConfig::default());
    let mut b = Simulation::new(&backward, LayoutConfig::default());
    run(&mut a);
    run(&mut b);
    assert_eq!(by_id(&forward, &a), by_id(&backward, &b));
}

#[test]
fn converges_and_stops_after_about_300_ticks() {
    let graph = random_graph(60, 90);
    let mut sim = Simulation::new(&graph, LayoutConfig::default());
    assert!(sim.is_active());
    let ticks = run(&mut sim);
    assert!((295..=305).contains(&ticks), "{ticks}");
    assert!(!sim.is_active());
    assert!(sim.alpha() < 0.001);
    let still = sim.positions().to_vec();
    assert!(!sim.tick());
    assert_eq!(sim.positions(), still);
    sim.reheat(0.5);
    assert!(sim.is_active());
    assert_eq!(sim.alpha(), 0.5);
    sim.reheat(0.1);
    assert_eq!(sim.alpha(), 0.5);
}

#[test]
fn linked_nodes_end_closer_than_unlinked_ones() {
    for config in [LayoutConfig::default(), LayoutConfig::d3()] {
        let graph = notes(&["a", "b", "c", "d"], &[("a", "b"), ("c", "d")]);
        let mut sim = Simulation::new(&graph, config);
        run(&mut sim);
        let p = sim.positions();
        assert!(distance(p[0], p[1]) < distance(p[0], p[2]));
        assert!(distance(p[2], p[3]) < distance(p[1], p[3]));
    }
}

#[test]
fn collision_keeps_nodes_from_overlapping() {
    let config = LayoutConfig {
        charge: 0.0,
        ..LayoutConfig::default()
    };
    let graph = random_graph(80, 79);
    let mut sim = Simulation::new(&graph, config);
    run(&mut sim);
    let p = sim.positions();
    for i in 0..p.len() {
        for j in i + 1..p.len() {
            let min = (sim.radius(i) + sim.radius(j)) * 0.6;
            assert!(distance(p[i], p[j]) > min, "{i} and {j} overlap");
        }
    }
}

#[test]
fn pinned_node_stays_exactly_put_and_keeps_the_simulation_active() {
    let graph = random_graph(50, 80);
    let mut sim = Simulation::new(&graph, LayoutConfig::default());
    sim.pin(3, 123.25, -77.5);
    assert_eq!(sim.positions()[3], [123.25, -77.5]);
    for _ in 0..600 {
        assert!(sim.tick());
        assert_eq!(sim.positions()[3], [123.25, -77.5]);
    }
    sim.unpin(3);
    run(&mut sim);
    assert!(!sim.is_active());
    assert_ne!(sim.positions()[3], [123.25, -77.5]);
}

#[test]
fn dragging_a_settled_node_wakes_the_graph() {
    let graph = notes(&["a", "b"], &[("a", "b")]);
    let mut sim = Simulation::new(&graph, LayoutConfig::default());
    run(&mut sim);
    let before = sim.positions()[1];
    sim.pin(0, 500.0, 500.0);
    assert!(sim.is_active());
    for _ in 0..60 {
        sim.tick();
    }
    assert!(distance(sim.positions()[1], [500.0, 500.0]) < distance(before, [500.0, 500.0]));
    sim.unpin(0);
    run(&mut sim);
}

#[test]
fn invalid_pins_are_ignored() {
    let graph = notes(&["a"], &[]);
    let mut sim = Simulation::new(&graph, LayoutConfig::default());
    run(&mut sim);
    sim.pin(9, 1.0, 1.0);
    sim.pin(0, f32::NAN, 0.0);
    sim.unpin(9);
    sim.unpin(0);
    assert!(!sim.is_active());
}

#[test]
fn update_graph_preserves_surviving_positions() {
    let mut graph = random_graph(40, 60);
    let mut sim = Simulation::new(&graph, LayoutConfig::default());
    run(&mut sim);
    let before = by_id(&graph, &sim);

    // Same topology: nothing moves and no frames are requested.
    sim.update_graph(&graph);
    assert!(!sim.is_active());

    let added = graph.add_node(node("new", NodeKind::Note));
    graph.add_edge(added, 5, EdgeKind::Link);
    sim.update_graph(&graph);
    assert!(sim.is_active());
    let after = by_id(&graph, &sim);
    for (id, position) in &before {
        assert_eq!(after[id], *position);
    }
    // Born next to its neighbour.
    assert!(distance(after["new"], after["n5"]) < 20.0);

    // Removing and reordering keeps positions by id.
    let kept = notes(&["new", "n7", "n5"], &[("new", "n5")]);
    sim.update_graph(&kept);
    let trimmed = by_id(&kept, &sim);
    assert_eq!(trimmed.len(), 3);
    for (id, position) in &trimmed {
        assert_eq!(after[id], *position);
    }
    run(&mut sim);
    assert!(all_finite(&sim));
}

#[test]
fn a_node_that_comes_back_starts_where_it_was() {
    let all = notes(&["a", "b", "c"], &[("a", "b")]);
    let mut sim = Simulation::new(&all, LayoutConfig::default());
    run(&mut sim);
    let before = by_id(&all, &sim);
    // Filtered out in two steps, then shown again.
    sim.update_graph(&notes(&["a", "b"], &[("a", "b")]));
    sim.update_graph(&notes(&["a"], &[]));
    sim.update_graph(&all);
    let after = by_id(&all, &sim);
    assert_eq!(after["b"], before["b"]);
    assert_eq!(after["c"], before["c"]);
}

#[test]
fn update_graph_keeps_pins_by_id_and_releases_removed_ones() {
    let graph = notes(&["a", "b"], &[]);
    let mut sim = Simulation::new(&graph, LayoutConfig::default());
    sim.pin(1, 10.0, 20.0);
    let reordered = notes(&["b", "a", "c"], &[]);
    sim.update_graph(&reordered);
    sim.tick();
    assert_eq!(sim.positions()[0], [10.0, 20.0]);
    sim.update_graph(&notes(&["a", "c"], &[]));
    run(&mut sim);
}

#[test]
fn hit_testing_and_bounds() {
    let graph = notes(&["a", "b"], &[]);
    let mut sim = Simulation::new(&graph, LayoutConfig::default());
    sim.pin(0, -10.0, 0.0);
    sim.pin(1, 30.0, 5.0);
    assert_eq!(sim.nearest(-9.0, 1.0, 5.0), Some(0));
    assert_eq!(sim.nearest(25.0, 5.0, 100.0), Some(1));
    assert_eq!(sim.nearest(10.0, 0.0, 5.0), None);
    let bounds = sim.bounds().unwrap();
    assert_eq!((bounds.min, bounds.max), ([-10.0, 0.0], [30.0, 5.0]));
}

#[test]
fn coincident_nodes_separate_without_nan() {
    for config in [LayoutConfig::default(), LayoutConfig::d3()] {
        let graph = notes(&["a", "b", "c", "d"], &[("a", "b"), ("b", "c")]);
        let mut sim = Simulation::new(&graph, config);
        for i in 0..4 {
            sim.pin(i, 0.0, 0.0);
        }
        sim.tick();
        for i in 0..4 {
            sim.unpin(i);
        }
        run(&mut sim);
        assert!(all_finite(&sim));
        let p = sim.positions();
        for i in 0..4 {
            for j in i + 1..4 {
                assert!(distance(p[i], p[j]) > 1.0);
            }
        }
    }
}

#[test]
fn empty_and_single_node_graphs() {
    let mut sim = Simulation::new(&Graph::default(), LayoutConfig::default());
    assert!(!sim.is_active());
    assert!(!sim.tick());
    assert!(sim.positions().is_empty());
    assert!(sim.bounds().is_none());
    assert_eq!(sim.nearest(0.0, 0.0, 100.0), None);
    sim.update_graph(&notes(&["a"], &[]));
    assert!(sim.is_active());
    run(&mut sim);
    assert!(all_finite(&sim));
    sim.update_graph(&Graph::default());
    assert!(!sim.is_active());
}

#[test]
fn settle_runs_to_rest_at_once() {
    let graph = random_graph(30, 40);
    let mut sim = Simulation::new(&graph, LayoutConfig::default());
    sim.settle(1_000);
    assert!(!sim.is_active());
}

/// Port of Kayro's "full 800-node query limit without dropping identities".
#[test]
fn lays_out_a_long_800_node_chain() {
    let mut graph = Graph::default();
    for i in 0..800 {
        graph.add_node(node(&i.to_string(), NodeKind::Note));
        if i > 0 {
            graph.add_edge(i, i - 1, EdgeKind::Link);
        }
    }
    let mut sim = Simulation::new(&graph, LayoutConfig::default());
    run(&mut sim);
    assert_eq!(sim.positions().len(), 800);
    assert!(all_finite(&sim));
}

#[test]
fn runs_300_ticks_on_2000_nodes() {
    let graph = random_graph(2_000, 4_000);
    let mut sim = Simulation::new(&graph, LayoutConfig::default());
    for _ in 0..300 {
        sim.tick();
    }
    assert!(all_finite(&sim));
}

#[test]
#[ignore = "timing: cargo test -p quetzal_graph --release -- --ignored --nocapture"]
fn release_tick_time_on_2000_nodes() {
    let graph = random_graph(2_000, 4_000);
    let mut sim = Simulation::new(&graph, LayoutConfig::default());
    let mut times = Vec::with_capacity(300);
    for _ in 0..300 {
        let start = Instant::now();
        sim.tick();
        times.push(start.elapsed().as_secs_f64() * 1_000.0);
    }
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    times.sort_by(f64::total_cmp);
    let (median, p95, max) = (times[150], times[284], times[299]);
    println!("2000 nodes / 4000 edges: mean {mean:.3} ms, median {median:.3} ms, p95 {p95:.3} ms, max {max:.3} ms");
    // The median, so that a busy machine does not fail the test.
    assert!(median < 4.0);
}

#[test]
fn new_parameters_keep_positions_and_reheat() {
    let graph = common::notes(&["a", "b"], &[("a", "b")]);
    let mut sim = Simulation::new(&graph, LayoutConfig::default());
    sim.settle(1000);
    let before = sim.positions().to_vec();
    let longer = LayoutConfig {
        link_distance: 200.0,
        ..LayoutConfig::default()
    };
    sim.set_config(&graph, longer);
    assert_eq!(sim.positions(), before);
    assert!(sim.is_active());
    sim.settle(1000);
    let after = sim.positions();
    let span = |p: &[[f32; 2]]| (p[0][0] - p[1][0]).hypot(p[0][1] - p[1][1]);
    assert!(span(after) > span(&before) + 50.0);
}
