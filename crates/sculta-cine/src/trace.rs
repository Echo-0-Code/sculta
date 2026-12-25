//! Rays against a frame's triangles, for the photoreal style: a 4-wide bounding
//! volume hierarchy over world-space triangles, split by the surface area heuristic.

use crate::math::{add, cross, dot, scale, sub, V3};

/// A world-space triangle and the part and triangle it came from.
#[derive(Clone, Copy)]
pub(crate) struct Tri {
    pub v0: V3,
    pub e1: V3,
    pub e2: V3,
    pub part: u32,
    pub tri: u32,
    /// Stops every ray: no alpha, holes or glass to look up.
    pub solid: bool,
}

/// Where a ray meets a triangle, with the weights of its second and third corners.
#[derive(Clone, Copy)]
pub(crate) struct Hit {
    pub t: f32,
    pub b: [f32; 2],
    pub tri: Tri,
}

#[derive(Clone, Copy)]
struct Bounds {
    lo: V3,
    hi: V3,
}

impl Bounds {
    const EMPTY: Bounds = Bounds { lo: [f32::INFINITY; 3], hi: [f32::NEG_INFINITY; 3] };

    fn with(self, o: Bounds) -> Bounds {
        Bounds { lo: [0, 1, 2].map(|k| self.lo[k].min(o.lo[k])), hi: [0, 1, 2].map(|k| self.hi[k].max(o.hi[k])) }
    }

    fn of(t: &Tri) -> Bounds {
        let (b, c) = (add(t.v0, t.e1), add(t.v0, t.e2));
        let mut out = Bounds::EMPTY;
        for p in [t.v0, b, c] {
            out = out.with(Bounds { lo: p, hi: p });
        }
        out
    }

    fn half_area(&self) -> f32 {
        let d = sub(self.hi, self.lo);
        if d[0] < 0.0 { 0.0 } else { d[0] * d[1] + d[1] * d[2] + d[2] * d[0] }
    }

    fn centre(&self) -> V3 {
        scale(add(self.lo, self.hi), 0.5)
    }
}

/// Four children side by side: bounds by axis, then what each holds.
#[repr(align(64))]
struct Node {
    lo: [[f32; 4]; 3],
    hi: [[f32; 4]; 3],
    /// First triangle of a leaf, or the child node.
    at: [u32; 4],
    /// Triangles in a leaf; 0 for a child node.
    count: [u32; 4],
}

/// Most triangles in a leaf.
const LEAF: usize = 4;
const BINS: usize = 16;
/// Levels split by cost; below them ranges are halved, which bounds the depth.
const BY_COST: usize = 16;
/// Enough for any tree: a level leaves at most three nodes waiting, and halving
/// every triangle a u32 can count takes 16 levels more.
const STACK: usize = 96;

pub(crate) struct Bvh {
    nodes: Vec<Node>,
    tris: Vec<Tri>,
    /// Bounds of everything.
    pub lo: V3,
    pub hi: V3,
}

struct Prim {
    bounds: Bounds,
    centre: V3,
    index: u32,
}

impl Bvh {
    pub fn new(tris: &[Tri]) -> Bvh {
        let mut prims: Vec<Prim> = tris
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let bounds = Bounds::of(t);
                Prim { bounds, centre: bounds.centre(), index: i as u32 }
            })
            .collect();
        let all = prims.iter().fold(Bounds::EMPTY, |b, p| b.with(p.bounds));
        let mut nodes = Vec::with_capacity(tris.len() / 6 + 1);
        if !prims.is_empty() {
            build(&mut nodes, &mut prims, 0, 0);
        }
        Bvh { nodes, tris: prims.iter().map(|p| tris[p.index as usize]).collect(), lo: all.lo, hi: all.hi }
    }

    /// Call `leaf` with each triangle near the ray, nearest boxes first, until it
    /// returns false. `leaf` may shorten the ray.
    #[inline]
    fn walk(&self, o: V3, d: V3, far: &mut f32, mut leaf: impl FnMut(&Tri, &mut f32) -> bool) {
        if self.nodes.is_empty() {
            return;
        }
        // A zero component would make 0 * infinity below.
        let inv = d.map(|c| 1.0 / if c.abs() < 1e-18 { 1e-18f32.copysign(c) } else { c });
        let mut stack = [(0u32, 0u32, 0.0f32); STACK];
        let mut n = 1;
        while n > 0 {
            n -= 1;
            let (at, count, near) = stack[n];
            if near > *far {
                continue;
            }
            if count > 0 {
                for t in &self.tris[at as usize..(at + count) as usize] {
                    if !leaf(t, far) {
                        return;
                    }
                }
                continue;
            }
            let node = &self.nodes[at as usize];
            let mut t0 = [0.0f32; 4];
            let mut t1 = [*far; 4];
            for k in 0..3 {
                let (near, far) = if inv[k] >= 0.0 { (&node.lo[k], &node.hi[k]) } else { (&node.hi[k], &node.lo[k]) };
                for i in 0..4 {
                    let a = (near[i] - o[k]) * inv[k];
                    // Rounded outwards, so a ray along a face is not lost.
                    let b = (far[i] - o[k]) * inv[k] * 1.000_001;
                    t0[i] = if a > t0[i] { a } else { t0[i] };
                    t1[i] = if b < t1[i] { b } else { t1[i] };
                }
            }
            // Push the hit children far to near.
            let first = n;
            for i in 0..4 {
                if t0[i] <= t1[i] && node.at[i] != u32::MAX && n < STACK {
                    let mut j = n;
                    while j > first && stack[j - 1].2 < t0[i] {
                        stack[j] = stack[j - 1];
                        j -= 1;
                    }
                    stack[j] = (node.at[i], node.count[i], t0[i]);
                    n += 1;
                }
            }
        }
    }

    /// The nearest triangle within `far` along the unit direction `d`.
    pub fn closest(&self, o: V3, d: V3, mut far: f32) -> Option<Hit> {
        let mut best = None;
        self.walk(o, d, &mut far, |tri, far| {
            if let Some((t, b)) = meet(tri, o, d, *far) {
                *far = t;
                best = Some(Hit { t, b, tri: *tri });
            }
            true
        });
        best
    }

    /// The share of light that gets `far` along a ray: 0 behind anything solid, else
    /// the product of `through` over what it crosses.
    pub fn clear(&self, o: V3, d: V3, mut far: f32, mut through: impl FnMut(&Hit) -> V3) -> V3 {
        let mut left = [1.0f32; 3];
        self.walk(o, d, &mut far, |tri, far| {
            if let Some((t, b)) = meet(tri, o, d, *far) {
                left = if tri.solid { [0.0; 3] } else { crate::math::mul(left, through(&Hit { t, b, tri: *tri })) };
            }
            left[0] + left[1] + left[2] > 1e-5
        });
        if left[0] + left[1] + left[2] > 1e-5 { left } else { [0.0; 3] }
    }
}

/// Möller-Trumbore, both sides, with a hair of overlap so rays do not slip between neighbours.
#[inline]
fn meet(t: &Tri, o: V3, d: V3, far: f32) -> Option<(f32, [f32; 2])> {
    const SLACK: f32 = 1e-6;
    let p = cross(d, t.e2);
    let det = dot(t.e1, p);
    if det == 0.0 {
        return None;
    }
    let inv = 1.0 / det;
    let s = sub(o, t.v0);
    let u = dot(s, p) * inv;
    if !(-SLACK..=1.0 + SLACK).contains(&u) {
        return None;
    }
    let q = cross(s, t.e1);
    let v = dot(d, q) * inv;
    if v < -SLACK || u + v > 1.0 + SLACK {
        return None;
    }
    let at = dot(t.e2, q) * inv;
    (at > 0.0 && at < far).then_some((at, [u, v]))
}

/// Add the node for `prims` (which start at `base` in the final order); returns its index.
fn build(nodes: &mut Vec<Node>, prims: &mut [Prim], base: usize, depth: usize) -> u32 {
    let me = nodes.len();
    nodes.push(Node { lo: [[f32::INFINITY; 4]; 3], hi: [[f32::NEG_INFINITY; 4]; 3], at: [u32::MAX; 4], count: [0; 4] });
    let bounds = |p: &[Prim]| p.iter().fold(Bounds::EMPTY, |b, p| b.with(p.bounds));
    // Split the costliest range until there are four, or nothing worth splitting.
    let mut ranges = vec![(0, prims.len(), bounds(prims))];
    while ranges.len() < 4 {
        let cost = |r: &(usize, usize, Bounds)| r.2.half_area() * (r.1 - r.0) as f32;
        let Some(k) = (0..ranges.len()).filter(|&i| ranges[i].1 - ranges[i].0 > LEAF).max_by(|&a, &b| cost(&ranges[a]).total_cmp(&cost(&ranges[b]))) else {
            break;
        };
        let (a, b, _) = ranges.swap_remove(k);
        let mid = a + split(&mut prims[a..b], depth);
        ranges.push((a, mid, bounds(&prims[a..mid])));
        ranges.push((mid, b, bounds(&prims[mid..b])));
    }
    for (i, (a, b, bb)) in ranges.into_iter().enumerate() {
        let (at, count) = if b - a <= LEAF { ((base + a) as u32, (b - a) as u32) } else { (build(nodes, &mut prims[a..b], base + a, depth + 1), 0) };
        let node = &mut nodes[me];
        for k in 0..3 {
            node.lo[k][i] = bb.lo[k];
            node.hi[k][i] = bb.hi[k];
        }
        (node.at[i], node.count[i]) = (at, count);
    }
    me as u32
}

/// Order `prims` into two groups and return where the second starts.
fn split(prims: &mut [Prim], depth: usize) -> usize {
    let c = prims.iter().fold(Bounds::EMPTY, |b, p| b.with(Bounds { lo: p.centre, hi: p.centre }));
    let size = sub(c.hi, c.lo);
    let bin = |p: &Prim, k: usize| (((p.centre[k] - c.lo[k]) / size[k] * BINS as f32) as usize).min(BINS - 1);
    let mut best: Option<(f32, usize, usize)> = None;
    for k in (0..3).filter(|&k| size[k] > 0.0 && depth < BY_COST) {
        let mut bins = [(Bounds::EMPTY, 0usize); BINS];
        for p in prims.iter() {
            let b = &mut bins[bin(p, k)];
            *b = (b.0.with(p.bounds), b.1 + 1);
        }
        let mut right = [0.0f32; BINS];
        let mut acc = (Bounds::EMPTY, 0usize);
        for i in (1..BINS).rev() {
            acc = (acc.0.with(bins[i].0), acc.1 + bins[i].1);
            right[i] = acc.0.half_area() * acc.1 as f32;
        }
        let mut acc = (Bounds::EMPTY, 0usize);
        for i in 1..BINS {
            acc = (acc.0.with(bins[i - 1].0), acc.1 + bins[i - 1].1);
            let cost = acc.0.half_area() * acc.1 as f32 + right[i];
            if acc.1 > 0 && acc.1 < prims.len() && best.is_none_or(|b| cost < b.0) {
                best = Some((cost, k, i));
            }
        }
    }
    if let Some((_, k, at)) = best {
        let mut n = 0;
        for i in 0..prims.len() {
            if bin(&prims[i], k) < at {
                prims.swap(i, n);
                n += 1;
            }
        }
        return n;
    }
    let k = if size[0] >= size[1] && size[0] >= size[2] { 0 } else if size[1] >= size[2] { 1 } else { 2 };
    let mid = prims.len() / 2;
    prims.select_nth_unstable_by(mid, |a, b| a.centre[k].total_cmp(&b.centre[k]));
    mid
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::norm;

    /// A repeatable value in 0..1.
    fn r(i: u32) -> f32 {
        let mut x = i.wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995;
        x = (x ^ (x >> 15)).wrapping_mul(0x2c1b_3c6d);
        x = (x ^ (x >> 12)).wrapping_mul(0x297a_2d39);
        ((x ^ (x >> 15)) >> 8) as f32 / (1u32 << 24) as f32
    }

    fn soup(n: u32) -> Vec<Tri> {
        (0..n)
            .map(|i| {
                let v = |k: u32, s: f32| [0, 1, 2].map(|a| (r(i * 9 + k * 3 + a) - 0.5) * s);
                Tri { v0: v(0, 10.0), e1: v(1, 2.0), e2: v(2, 2.0), part: 0, tri: i, solid: i % 3 != 0 }
            })
            .collect()
    }

    #[test]
    fn the_tree_finds_what_testing_every_triangle_finds() {
        let tris = soup(3000);
        let bvh = Bvh::new(&tris);
        let mut hits = 0;
        for i in 0..2000 {
            let v = |k: u32, s: f32| [0, 1, 2].map(|a| (r(900_000 + i * 6 + k * 3 + a) - 0.5) * s);
            // Some rays run along an axis.
            let d = if i % 10 == 0 { [0.0, 0.0, 1.0] } else { norm(v(1, 1.0)) };
            let o = v(0, 12.0);
            let brute = tris.iter().filter_map(|t| meet(t, o, d, f32::INFINITY).map(|h| (h.0, t.tri))).min_by(|a, b| a.0.total_cmp(&b.0));
            let got = bvh.closest(o, d, f32::INFINITY).map(|h| (h.t, h.tri.tri));
            assert_eq!(got, brute, "ray {i}");
            let blocked = tris.iter().any(|t| t.solid && meet(t, o, d, 4.0).is_some());
            assert_eq!(bvh.clear(o, d, 4.0, |_| [1.0; 3]) == [0.0; 3], blocked, "shadow ray {i}");
            hits += u32::from(brute.is_some());
        }
        assert!(hits > 500, "the test's rays hit something: {hits}");
    }

    #[test]
    fn triangles_all_in_one_place_still_make_a_tree() {
        let one = Tri { v0: [0.0; 3], e1: [1.0, 0.0, 0.0], e2: [0.0, 1.0, 0.0], part: 0, tri: 0, solid: true };
        let bvh = Bvh::new(&vec![one; 1000]);
        assert!(bvh.closest([0.2, 0.2, 1.0], [0.0, 0.0, -1.0], 10.0).is_some_and(|h| (h.t - 1.0).abs() < 1e-6));
        assert!(Bvh::new(&[]).closest([0.0; 3], [0.0, 0.0, 1.0], 1.0).is_none());
    }
}
