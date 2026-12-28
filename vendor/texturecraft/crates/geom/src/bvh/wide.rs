//! The binary tree folded into a four-wide one for ray casts: four boxes are tested at once

use glam::{Vec3, Vec3A, Vec4};

use super::Node;

/// Up to four subtrees of the binary tree, their bounds side by side by axis
#[derive(Clone, Copy, Debug)]
pub(super) struct Wide {
    lo: [Vec4; 3],
    hi: [Vec4; 3],
    /// Leaf: first triangle in `order`; inner: index of the wide node
    pub(super) first: [u32; 4],
    /// Triangles in a leaf; 0 for an inner node
    pub(super) count: [u32; 4],
    /// A leaf's longest side, which bounds both triangle edges
    pub(super) extent: [f32; 4],
    /// One bit per slot in use
    used: u32,
}

/// A ray's origin and inverse direction, each axis spread over the four boxes
pub(super) struct Spread {
    origin: [Vec4; 3],
    inverse: [Vec4; 3],
    /// An axis the ray does not move along, whose inverse is infinite
    flat: bool,
}

impl Spread {
    pub(super) fn new(o: Vec3, d: Vec3) -> Spread {
        let inv = Vec3::ONE / d;
        Spread { origin: o.to_array().map(Vec4::splat), inverse: inv.to_array().map(Vec4::splat), flat: !inv.is_finite() }
    }
}

impl Wide {
    /// Entry distances of the boxes the ray meets before `tmax`, and one bit for each
    #[inline]
    pub(super) fn slabs(&self, ray: &Spread, tmax: f32) -> (Vec4, u32) {
        let (mut near, mut far) = (Vec4::ZERO, Vec4::splat(tmax));
        for axis in 0..3 {
            let (mut t0, mut t1) = ((self.lo[axis] - ray.origin[axis]) * ray.inverse[axis], (self.hi[axis] - ray.origin[axis]) * ray.inverse[axis]);
            // A ray lying in a slab plane gives 0·∞ = NaN: it is inside that slab, so the axis does
            // not bound the hit.
            if ray.flat {
                let open = t0.is_nan_mask() | t1.is_nan_mask();
                t0 = Vec4::select(open, Vec4::NEG_INFINITY, t0);
                t1 = Vec4::select(open, Vec4::INFINITY, t1);
            }
            near = near.max(t0.min(t1));
            far = far.min(t0.max(t1));
        }
        (near, near.cmple(far).bitmask() & self.used)
    }
}

/// Half the surface area, which says how often a ray meets a box
fn area(n: &Node) -> f32 {
    let d = (n.hi - n.lo).max(Vec3A::ZERO);
    d.x * d.y + d.y * d.z + d.z * d.x
}

/// Fold the tree under `nodes[0]`, always opening the largest inner box next
pub(super) fn fold(nodes: &[Node]) -> Vec<Wide> {
    let empty = Wide { lo: [Vec4::INFINITY; 3], hi: [Vec4::NEG_INFINITY; 3], first: [0; 4], count: [0; 4], extent: [0.0; 4], used: 0 };
    let mut wide = vec![empty];
    // Wide node to fill, and the binary node it stands for
    let mut pending = vec![(0usize, 0usize)];
    while let Some((target, source)) = pending.pop() {
        // The tree of a mesh without triangles is one empty node, which is not an inner one.
        let Some(root) = nodes.get(source).filter(|_| nodes.len() > 1 || nodes.first().is_some_and(|n| n.count > 0)) else { continue };
        let mut slots = vec![source];
        if root.count == 0 {
            slots = vec![root.first as usize, root.first as usize + 1];
        }
        while slots.len() < 4 {
            let largest = slots
                .iter()
                .enumerate()
                .filter_map(|(slot, &i)| nodes.get(i).filter(|n| n.count == 0).map(|n| (slot, n)))
                .max_by(|a, b| area(a.1).total_cmp(&area(b.1)));
            let Some((slot, open)) = largest else { break };
            let child = open.first as usize;
            slots.splice(slot..=slot, [child, child + 1]);
        }

        let mut folded = empty;
        for (slot, &i) in slots.iter().enumerate() {
            let Some(n) = nodes.get(i) else { continue };
            for axis in 0..3 {
                folded.lo[axis][slot] = n.lo[axis];
                folded.hi[axis][slot] = n.hi[axis];
            }
            folded.used |= 1 << slot;
            folded.count[slot] = n.count;
            folded.extent[slot] = (n.hi - n.lo).max_element();
            if n.count > 0 {
                folded.first[slot] = n.first;
            } else {
                folded.first[slot] = wide.len() as u32;
                pending.push((wide.len(), i));
                wide.push(empty);
            }
        }
        if let Some(node) = wide.get_mut(target) {
            *node = folded;
        }
    }
    wide
}
