#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Port of Kayro's `engine-math.test.ts`.

use quetzal_graph::node_radius;
use quetzal_graph::view::{approach, fit_camera, label_opacity, zoom_around, Camera, MAX_ZOOM};

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

#[test]
fn grows_nodes_with_their_connections_and_the_size_setting() {
    assert!(node_radius(0, 1.0) < node_radius(9, 1.0));
    assert!(close(node_radius(4, 2.0), node_radius(4, 1.0) * 2.0));
}

#[test]
fn fades_labels_in_with_zoom_earlier_for_big_nodes() {
    assert_eq!(label_opacity(0.2, 1.1, 4.0), 0.0);
    assert_eq!(label_opacity(1.2, 1.1, 4.0), 1.0);
    let middle = label_opacity(0.8, 1.1, 4.0);
    assert!(middle > 0.0 && middle < 1.0);
    assert!(label_opacity(0.5, 1.1, 30.0) > label_opacity(0.5, 1.1, 4.0));
}

#[test]
fn zooms_around_the_pointer_and_respects_the_limits() {
    let start = Camera {
        x: 0.0,
        y: 0.0,
        k: 1.0,
    };
    let camera = zoom_around(start, 2.0, 100.0, 50.0);
    // The world point under the pointer stays under it.
    assert!(close((100.0 - camera.x) / camera.k, 100.0));
    assert!(close((50.0 - camera.y) / camera.k, 50.0));
    let near_max = Camera { k: 5.0, ..start };
    assert_eq!(zoom_around(near_max, 10.0, 0.0, 0.0).k, MAX_ZOOM);
}

#[test]
fn frames_points_and_eases_towards_a_target() {
    let points = [[-100.0, -50.0], [100.0, 50.0]];
    let camera = fit_camera(&points, 800.0, 600.0, 80.0).unwrap();
    assert!(close(camera.x, 0.0));
    assert!(close(camera.y, 0.0));
    assert!(camera.k > 1.0);
    assert!(fit_camera(&[], 800.0, 600.0, 80.0).is_none());
    assert!(fit_camera(&points, 0.0, 600.0, 80.0).is_none());
    assert_eq!(approach(0.0, 10.0, 0.5), 5.0);
    assert_eq!(approach(9.9999, 10.0, 0.5), 10.0);
}
