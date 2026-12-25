//! The forces, following `d3-force` 3.0.0 (`manyBody`, `link`, `collide`).

use crate::quadtree::{Quadtree, NONE};

/// d3's linear congruential generator, only used to separate coincident points.
pub(crate) struct Lcg(u32);

impl Lcg {
    pub fn new() -> Self {
        Self(1)
    }

    /// A tiny non-zero offset, as d3's `jiggle`.
    pub fn jiggle(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (f64::from(self.0) / 4_294_967_296.0 - 0.5) * 1e-6
    }
}

#[derive(Default)]
pub(crate) struct Scratch {
    pub tree: Quadtree,
    stack: Vec<u32>,
    predicted: Vec<[f64; 2]>,
    flat: Vec<Flat>,
    /// Bodies in the order of the tree, so neighbours are processed together.
    spatial: Vec<u32>,
}

/// A many-body cell in preorder: its subtree is the run up to `skip`.
struct Flat {
    x: f64,
    y: f64,
    value: f64,
    size2: f64,
    /// First body of a leaf, `NONE` for an internal cell.
    body: u32,
    skip: u32,
}

pub(crate) struct ManyBody {
    pub strength: f64,
    pub theta: f64,
    pub distance_min: f64,
    pub distance_max: f64,
}

impl ManyBody {
    pub fn apply(
        &self,
        pos: &[[f64; 2]],
        vel: &mut [[f64; 2]],
        alpha: f64,
        rng: &mut Lcg,
        scratch: &mut Scratch,
    ) {
        if self.strength == 0.0 {
            return;
        }
        let Scratch {
            tree,
            stack,
            flat,
            spatial,
            ..
        } = scratch;
        tree.build(pos);
        self.accumulate(tree, pos);
        flatten(tree, stack, flat, spatial);
        let theta2 = self.theta * self.theta;
        let min2 = self.distance_min * self.distance_min;
        let max2 = self.distance_max * self.distance_max;
        // Keeps the direction random and the force bounded for very close points.
        let limit = |x: &mut f64, y: &mut f64, l: &mut f64, rng: &mut Lcg| {
            if *x == 0.0 {
                *x = rng.jiggle();
                *l += *x * *x;
            }
            if *y == 0.0 {
                *y = rng.jiggle();
                *l += *y * *y;
            }
            if *l < min2 {
                *l = (min2 * *l).sqrt();
            }
        };

        for &body in spatial.iter() {
            let i = body as usize;
            let p = pos[i];
            let mut v = vel[i];
            let mut index = 0;
            while let Some(cell) = flat.get(index) {
                let mut x = cell.x - p[0];
                let mut y = cell.y - p[1];
                let mut l = x * x + y * y;
                // Far enough: treat the whole cell as one body.
                if cell.size2 < l * theta2 {
                    if l < max2 {
                        limit(&mut x, &mut y, &mut l, rng);
                        let w = cell.value * alpha / l;
                        v[0] += x * w;
                        v[1] += y * w;
                    }
                    index = cell.skip as usize;
                    continue;
                }
                index += 1;
                let mut other = cell.body;
                if other == NONE || l >= max2 || (other == body && tree.next[i] == NONE) {
                    continue;
                }
                limit(&mut x, &mut y, &mut l, rng);
                let w = self.strength * alpha / l;
                while other != NONE {
                    if other != body {
                        v[0] += x * w;
                        v[1] += y * w;
                    }
                    other = tree.next[other as usize];
                }
            }
            vel[i] = v;
        }
    }

    /// Total strength and center of charge of every cell.
    fn accumulate(&self, tree: &mut Quadtree, pos: &[[f64; 2]]) {
        for index in (0..tree.cells.len()).rev() {
            let mut cell = tree.cells[index];
            if cell.body == NONE {
                let (mut value, mut x, mut y) = (0.0, 0.0, 0.0);
                for child in cell.children {
                    if child != 0 {
                        let child = &tree.cells[child as usize];
                        value += child.value;
                        x += child.value * child.x;
                        y += child.value * child.y;
                    }
                }
                cell.value = value;
                cell.x = x / value;
                cell.y = y / value;
            } else {
                [cell.x, cell.y] = pos[cell.body as usize];
                cell.value = 0.0;
                let mut body = cell.body;
                while body != NONE {
                    cell.value += self.strength;
                    body = tree.next[body as usize];
                }
            }
            tree.cells[index] = cell;
        }
    }
}

/// Lays the accumulated tree out in preorder.
fn flatten(tree: &Quadtree, stack: &mut Vec<u32>, flat: &mut Vec<Flat>, spatial: &mut Vec<u32>) {
    flat.clear();
    spatial.clear();
    stack.clear();
    if !tree.cells.is_empty() {
        stack.push(0);
    }
    // `NONE` entries close the subtree of the cell whose position follows them.
    while let Some(index) = stack.pop() {
        if index == NONE {
            if let Some(open) = stack.pop() {
                let end = flat.len() as u32;
                flat[open as usize].skip = end;
            }
            continue;
        }
        let cell = &tree.cells[index as usize];
        stack.push(flat.len() as u32);
        stack.push(NONE);
        flat.push(Flat {
            x: cell.x,
            y: cell.y,
            value: cell.value,
            size2: cell.size * cell.size,
            body: cell.body,
            skip: 0,
        });
        let mut body = cell.body;
        while body != NONE {
            spatial.push(body);
            body = tree.next[body as usize];
        }
        for &child in cell.children.iter().rev() {
            if child != 0 {
                stack.push(child);
            }
        }
    }
}

pub(crate) struct Link {
    pub source: usize,
    pub target: usize,
    pub distance: f64,
    pub strength: f64,
    /// Share of the correction taken by the target; the busier end moves less.
    pub bias: f64,
}

pub(crate) fn apply_links(
    links: &[Link],
    pos: &[[f64; 2]],
    vel: &mut [[f64; 2]],
    alpha: f64,
    rng: &mut Lcg,
) {
    for link in links {
        let (s, t) = (link.source, link.target);
        let mut x = pos[t][0] + vel[t][0] - pos[s][0] - vel[s][0];
        let mut y = pos[t][1] + vel[t][1] - pos[s][1] - vel[s][1];
        if x == 0.0 {
            x = rng.jiggle();
        }
        if y == 0.0 {
            y = rng.jiggle();
        }
        let length = (x * x + y * y).sqrt();
        let pull = (length - link.distance) / length * alpha * link.strength;
        x *= pull;
        y *= pull;
        vel[t][0] -= x * link.bias;
        vel[t][1] -= y * link.bias;
        vel[s][0] += x * (1.0 - link.bias);
        vel[s][1] += y * (1.0 - link.bias);
    }
}

pub(crate) fn apply_collide(
    radii: &[f64],
    strength: f64,
    pos: &[[f64; 2]],
    vel: &mut [[f64; 2]],
    rng: &mut Lcg,
    scratch: &mut Scratch,
) {
    if strength == 0.0 {
        return;
    }
    let Scratch {
        tree,
        stack,
        predicted,
        ..
    } = scratch;
    predicted.clear();
    predicted.extend(
        pos.iter()
            .zip(vel.iter())
            .map(|(p, v)| [p[0] + v[0], p[1] + v[1]]),
    );
    tree.build(predicted);
    // `value` holds the largest radius inside each cell.
    for index in (0..tree.cells.len()).rev() {
        let cell = tree.cells[index];
        let mut radius = 0.0_f64;
        if cell.body == NONE {
            for child in cell.children {
                if child != 0 {
                    radius = radius.max(tree.cells[child as usize].value);
                }
            }
        } else {
            let mut body = cell.body;
            while body != NONE {
                radius = radius.max(radii[body as usize]);
                body = tree.next[body as usize];
            }
        }
        tree.cells[index].value = radius;
    }

    for i in 0..pos.len() {
        let ri = radii[i];
        let ri2 = ri * ri;
        let xi = pos[i][0] + vel[i][0];
        let yi = pos[i][1] + vel[i][1];
        stack.clear();
        stack.push(0);
        while let Some(index) = stack.pop() {
            let cell = &tree.cells[index as usize];
            if cell.body == NONE {
                let reach = ri + cell.value;
                let outside = cell.x0 > xi + reach
                    || cell.x0 + cell.size < xi - reach
                    || cell.y0 > yi + reach
                    || cell.y0 + cell.size < yi - reach;
                if !outside {
                    for &child in cell.children.iter().rev() {
                        if child != 0 {
                            stack.push(child);
                        }
                    }
                }
                continue;
            }
            let mut body = cell.body;
            while body != NONE {
                let j = body as usize;
                body = tree.next[j];
                // Each pair is resolved once.
                if j <= i {
                    continue;
                }
                let rj = radii[j];
                let reach = ri + rj;
                let mut x = xi - pos[j][0] - vel[j][0];
                let mut y = yi - pos[j][1] - vel[j][1];
                let mut l = x * x + y * y;
                if l >= reach * reach {
                    continue;
                }
                if x == 0.0 {
                    x = rng.jiggle();
                    l += x * x;
                }
                if y == 0.0 {
                    y = rng.jiggle();
                    l += y * y;
                }
                let length = l.sqrt();
                let push = (reach - length) / length * strength;
                x *= push;
                y *= push;
                let share = rj * rj / (ri2 + rj * rj);
                vel[i][0] += x * share;
                vel[i][1] += y * share;
                vel[j][0] -= x * (1.0 - share);
                vel[j][1] -= y * (1.0 - share);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scatter(count: usize) -> Vec<[f64; 2]> {
        let mut seed = 7_u32;
        let mut next = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f64::from(seed) / 4_294_967_296.0 * 800.0 - 400.0
        };
        (0..count).map(|_| [next(), next()]).collect()
    }

    fn brute_force(pos: &[[f64; 2]], strength: f64) -> Vec<[f64; 2]> {
        pos.iter()
            .map(|a| {
                let mut v = [0.0; 2];
                for b in pos.iter().filter(|b| *b != a) {
                    let (x, y) = (b[0] - a[0], b[1] - a[1]);
                    let mut l = x * x + y * y;
                    if l < 1.0 {
                        l = l.sqrt();
                    }
                    v[0] += x * strength / l;
                    v[1] += y * strength / l;
                }
                v
            })
            .collect()
    }

    fn barnes_hut(pos: &[[f64; 2]], theta: f64) -> Vec<[f64; 2]> {
        let force = ManyBody {
            strength: -30.0,
            theta,
            distance_min: 1.0,
            distance_max: f64::INFINITY,
        };
        let mut vel = vec![[0.0; 2]; pos.len()];
        force.apply(pos, &mut vel, 1.0, &mut Lcg::new(), &mut Scratch::default());
        vel
    }

    /// Root mean square error relative to the root mean square force.
    fn error(actual: &[[f64; 2]], expected: &[[f64; 2]]) -> f64 {
        let (mut diff, mut total) = (0.0, 0.0);
        for (a, e) in actual.iter().zip(expected) {
            diff += (a[0] - e[0]).powi(2) + (a[1] - e[1]).powi(2);
            total += e[0].powi(2) + e[1].powi(2);
        }
        (diff / total).sqrt()
    }

    #[test]
    fn barnes_hut_is_close_to_brute_force() {
        let pos = scatter(150);
        let exact = brute_force(&pos, -30.0);
        assert!(error(&barnes_hut(&pos, 0.0), &exact) < 1e-9);
        let approximate = error(&barnes_hut(&pos, 0.9), &exact);
        assert!(approximate < 0.05, "{approximate}");
    }

    #[test]
    fn coincident_points_stay_finite_and_push_apart() {
        let pos = vec![[5.0, 5.0]; 3];
        let vel = barnes_hut(&pos, 0.9);
        assert!(vel.iter().flatten().all(|v| v.is_finite()));
        assert!(vel.iter().all(|v| v[0] != 0.0 || v[1] != 0.0));
    }
}
