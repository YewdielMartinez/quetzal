//! Arena quadtree shared by the many-body and collision forces.
//!
//! A cell is always created after its parent, so walking the arena backwards
//! visits children before parents. The arena is reused between ticks.

pub(crate) const NONE: u32 = u32::MAX;

/// Points closer than `side / 2^MAX_DEPTH` share a leaf, like coincident ones.
const MAX_DEPTH: u32 = 40;

#[derive(Clone, Copy)]
pub(crate) struct Cell {
    /// Child cells by quadrant; 0 (the root) means no child.
    pub children: [u32; 4],
    /// First body of a leaf, `NONE` for an internal cell.
    pub body: u32,
    pub x0: f64,
    pub y0: f64,
    pub size: f64,
    /// Aggregates filled by the force using the tree.
    pub x: f64,
    pub y: f64,
    pub value: f64,
}

impl Cell {
    fn new(x0: f64, y0: f64, size: f64, body: u32) -> Self {
        Self {
            children: [0; 4],
            body,
            x0,
            y0,
            size,
            x: 0.0,
            y: 0.0,
            value: 0.0,
        }
    }

    fn quadrant(&self, p: [f64; 2]) -> usize {
        let half = self.size / 2.0;
        usize::from(p[0] >= self.x0 + half) | usize::from(p[1] >= self.y0 + half) << 1
    }
}

#[derive(Default)]
pub(crate) struct Quadtree {
    pub cells: Vec<Cell>,
    /// Next body in the same leaf.
    pub next: Vec<u32>,
}

impl Quadtree {
    pub fn build(&mut self, points: &[[f64; 2]]) {
        self.cells.clear();
        self.next.clear();
        self.next.resize(points.len(), NONE);
        let mut min = [f64::INFINITY; 2];
        let mut max = [f64::NEG_INFINITY; 2];
        for p in points {
            for axis in 0..2 {
                min[axis] = min[axis].min(p[axis]);
                max[axis] = max[axis].max(p[axis]);
            }
        }
        if points.is_empty() {
            return;
        }
        let side = (max[0] - min[0]).max(max[1] - min[1]).max(1.0) * 1.000_001;
        self.cells.push(Cell::new(min[0], min[1], side, 0));
        for body in 1..points.len() {
            self.insert(points, body);
        }
    }

    fn insert(&mut self, points: &[[f64; 2]], body: usize) {
        let p = points[body];
        let mut cell = 0;
        let mut depth = 0;
        loop {
            let current = self.cells[cell];
            if current.body == NONE {
                let q = current.quadrant(p);
                if current.children[q] == 0 {
                    self.add_child(cell, q, body as u32);
                    return;
                }
                cell = current.children[q] as usize;
            } else {
                let head = points[current.body as usize];
                if head == p || depth >= MAX_DEPTH {
                    self.next[body] = current.body;
                    self.cells[cell].body = body as u32;
                    return;
                }
                // Split: push the resident down and try again from this cell.
                self.cells[cell].body = NONE;
                self.add_child(cell, current.quadrant(head), current.body);
                continue;
            }
            depth += 1;
        }
    }

    fn add_child(&mut self, parent: usize, quadrant: usize, body: u32) {
        let index = self.cells.len() as u32;
        let cell = &mut self.cells[parent];
        cell.children[quadrant] = index;
        let half = cell.size / 2.0;
        let x0 = cell.x0 + if quadrant & 1 == 1 { half } else { 0.0 };
        let y0 = cell.y0 + if quadrant & 2 == 2 { half } else { 0.0 };
        self.cells.push(Cell::new(x0, y0, half, body));
    }
}
