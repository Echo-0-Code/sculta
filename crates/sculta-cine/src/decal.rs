//! Decals: soft, ragged patches of colour projected onto the opaque surfaces
//! (oil stains, scorch marks, wet patches).

use crate::light::Surface;
use crate::math::{self, add, cross, dot, norm, scale, sub, V3};
use crate::shot::Decal;
use crate::sky;

/// A decal's frame, worked out once per render.
#[derive(Clone)]
pub struct Placed {
    centre: V3,
    /// Across the patch, scaled so the edge of the ellipse is at 1.
    u: V3,
    v: V3,
    /// The way it projects.
    w: V3,
    /// Distance from the centre beyond which nothing is touched.
    reach2: f32,
}

impl Placed {
    pub fn new(d: &Decal) -> Self {
        let w = norm(d.dir);
        // Any axis not along `w` gives a frame; `angle` turns it about `w`.
        let side = if w[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
        let u0 = norm(cross(side, w));
        let v0 = cross(w, u0);
        let (s, c) = d.angle.to_radians().sin_cos();
        let u = norm(add(scale(u0, c), scale(v0, s)));
        let v = cross(w, u);
        let r = d.radius[0].max(d.radius[1]) * (1.0 + d.ragged);
        Placed {
            centre: d.pos,
            u: scale(u, 1.0 / d.radius[0]),
            v: scale(v, 1.0 / d.radius[1]),
            w,
            reach2: r * r + d.depth * d.depth,
        }
    }
}

/// Lay every decal that reaches the world point `p` (normal `n`) over `surf`,
/// in order.
pub fn apply(placed: &[Placed], decals: &[Decal], p: V3, n: V3, surf: &mut Surface) {
    for (k, d) in placed.iter().zip(decals) {
        let r = sub(p, k.centre);
        if dot(r, r) > k.reach2 {
            continue;
        }
        // Only surfaces that face the projector, fading out near side-on.
        let facing = math::smoothstep(-0.15, -0.45, dot(n, k.w));
        let along = dot(r, k.w).abs();
        if facing <= 0.0 || along >= d.depth {
            continue;
        }
        let (x, y) = (dot(r, k.u), dot(r, k.v));
        // Noise in the patch's own units keeps the edge shape at any size.
        let wobble = d.ragged * 2.0 * (sky::fbm([2.0 * x, 2.0 * y, d.seed as f32 * 7.31], 3, 31) - 0.5);
        let e = (x * x + y * y).sqrt() + wobble;
        let mask = 1.0 - math::smoothstep(1.0 - d.soft, 1.0, e);
        let c = d.alpha * mask * facing * (1.0 - math::smoothstep(0.7 * d.depth, d.depth, along));
        if c > 0.0 {
            surf.base = math::lerp(surf.base, d.color, c);
            // A stain hides the metal under it.
            surf.metallic *= 1.0 - c;
            if let Some(rough) = d.roughness {
                surf.roughness += (rough - surf.roughness) * c;
            }
        }
    }
}
