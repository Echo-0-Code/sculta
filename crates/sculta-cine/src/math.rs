//! Small f32 vector and matrix helpers for the shot renderer.

pub type V3 = [f32; 3];

#[inline]
pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
#[inline]
pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[inline]
pub fn scale(a: V3, s: f32) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
#[inline]
pub fn mul(a: V3, b: V3) -> V3 {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
}
#[inline]
pub fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
#[inline]
pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
#[inline]
pub fn len(a: V3) -> f32 {
    dot(a, a).sqrt()
}
#[inline]
pub fn norm(a: V3) -> V3 {
    let l = len(a);
    if l > 1e-20 {
        scale(a, 1.0 / l)
    } else {
        [0.0, 0.0, 1.0]
    }
}
#[inline]
pub fn lerp(a: V3, b: V3, t: f32) -> V3 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// A rigid transform with uniform scale: `p' = rot * (s * p) + t`, rows of `rot` stored.
#[derive(Clone, Copy, Debug)]
pub struct Xform {
    pub rot: [V3; 3],
    pub scale: f32,
    pub t: V3,
}

impl Xform {
    pub const IDENTITY: Xform = Xform { rot: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]], scale: 1.0, t: [0.; 3] };

    /// Blender's XYZ Euler order: X applied first, then Y, then Z (degrees).
    pub fn from_euler_deg(loc: V3, euler: V3, s: f32) -> Xform {
        let [x, y, z] = euler.map(f32::to_radians);
        let (sx, cx) = x.sin_cos();
        let (sy, cy) = y.sin_cos();
        let (sz, cz) = z.sin_cos();
        // R = Rz * Ry * Rx
        let rot = [
            [cz * cy, cz * sy * sx - sz * cx, cz * sy * cx + sz * sx],
            [sz * cy, sz * sy * sx + cz * cx, sz * sy * cx - cz * sx],
            [-sy, cy * sx, cy * cx],
        ];
        Xform { rot, scale: s, t: loc }
    }

    #[inline]
    pub fn dir(&self, v: V3) -> V3 {
        [dot(self.rot[0], v), dot(self.rot[1], v), dot(self.rot[2], v)]
    }

    /// [`Xform::dir`] undone.
    #[inline]
    pub fn undo_dir(&self, v: V3) -> V3 {
        add(add(scale(self.rot[0], v[0]), scale(self.rot[1], v[1])), scale(self.rot[2], v[2]))
    }

    #[inline]
    pub fn point(&self, p: V3) -> V3 {
        add(scale(self.dir(p), self.scale), self.t)
    }

    pub fn is_identity(&self) -> bool {
        self.scale == 1.0 && self.t == [0.0; 3] && self.rot == Self::IDENTITY.rot
    }
}

/// 0 below `a`, 1 above `b`, and a smooth S between.
pub fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
