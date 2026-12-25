//! Graph model and force-directed layout for Quetzal. No UI dependencies.
//!
//! [`Graph`] holds notes and their relations, [`Simulation`] lays them out with
//! the semantics of `d3-force` 3, and [`view`] has the camera and label math.

mod forces;
mod graph;
mod quadtree;
mod sim;
pub mod view;

pub use graph::{Edge, EdgeKind, Filter, Graph, Node, NodeKind, BOARD_PREFIX};
pub use sim::{node_radius, Bounds, LayoutConfig, Simulation};
