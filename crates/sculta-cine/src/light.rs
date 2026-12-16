//! Lights for one frame: suns with orthographic shadow maps, and point lights.

use crate::math::{add, cross, dot, mul, norm, scale, sub, Xform, V3};
use crate::shot::Shot;
use crate::{Scene, View};

/// A light resolved for one frame.
pub struct FrameLight {
    /// Sun: unit vector towards the light. Point: position.
    pub vec: V3,
    pub point: bool,
    /// Linear radiance scale (colour x energy).
    pub rgb: V3,
    pub shadow: Option<ShadowMap>,
}

pub struct ShadowMap {
    size: usize,
    right: V3,
    up: V3,
    /// Direction the light travels.
    along: V3,
    origin: [f32; 2],
    texel: f32,
    depth: Vec<f32>,
}

/// The direction a sun's light travels for a Blender-style XYZ Euler rotation (local -Z).
pub fn sun_travel(rot: V3) -> V3 {
    Xform::from_euler_deg([0.0; 3], rot, 1.0).dir([0.0, 0.0, -1.0])
}

#[expect(clippy::too_many_arguments, reason = "one call site; the inputs are independent")]
pub fn frame_lights(shot: &Shot, scene: &Scene, view: &View, xf: &[Xform], alpha: &[f32], f: f32, tan: [f32; 2], bufs: &mut Vec<Vec<f32>>) -> Vec<FrameLight> {
    let mut out = Vec::with_capacity(shot.lights.len());
    let mut buf_i = 0;
    for l in &shot.lights {
        let rgb = scale(l.color.at(f), l.energy.at(f));
        if l.kind == "point" {
            let p = l.pos.as_ref().map_or([0.0; 3], |t| t.at(f));
            let p = l.group.as_ref().map_or(p, |g| shot.group_xform(g, f).point(p));
            out.push(FrameLight { vec: p, point: true, rgb: scale(rgb, 1.0 / (4.0 * std::f32::consts::PI)), shadow: None });
            continue;
        }
        let along = norm(l.dir.as_ref().map_or_else(|| sun_travel(l.rot.as_ref().map_or([0.0; 3], |r| r.at(f))), |d| d.at(f)));
        let shadow = l.shadow.then(|| {
            if bufs.len() <= buf_i {
                bufs.push(Vec::new());
            }
            let buf = std::mem::take(&mut bufs[buf_i]);
            buf_i += 1;
            build_shadow(scene, view, xf, alpha, along, tan, shot.shadows.size, shot.shadows.distance, buf)
        });
        out.push(FrameLight { vec: scale(along, -1.0), point: false, rgb, shadow });
    }
    out
}

/// Give the shadow buffers back for reuse next frame.
pub fn recycle(lights: Vec<FrameLight>, bufs: &mut [Vec<f32>]) {
    let mut i = 0;
    for l in lights {
        if let Some(s) = l.shadow {
            if i < bufs.len() {
                bufs[i] = s.depth;
            }
            i += 1;
        }
    }
}

#[expect(clippy::too_many_arguments, reason = "one call site; the inputs are independent")]
fn build_shadow(scene: &Scene, view: &View, xf: &[Xform], alpha: &[f32], along: V3, tan: [f32; 2], size: usize, distance: f32, mut depth: Vec<f32>) -> ShadowMap {
    let helper = if along[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
    let right = norm(cross(helper, along));
    let up = cross(along, right);
    let half = 0.5 * distance;
    let centre = add(view.eye, scale(view.fwd, half));
    let radius = (half * half + (tan[0] * distance).powi(2) + (tan[1] * distance).powi(2)).sqrt();
    let texel = 2.0 * radius / size as f32;
    // Snap to whole texels so the map does not shimmer as the camera moves.
    let snap = |v: f32| (v / texel).floor() * texel;
    let origin = [snap(dot(centre, right)) - radius, snap(dot(centre, up)) - radius];
    depth.clear();
    depth.resize(size * size, f32::INFINITY);
    let mut map = ShadowMap { size, right, up, along, origin, texel, depth };
    let mut pts: Vec<[f32; 3]> = Vec::new();
    for (pi, part) in scene.parts.iter().enumerate() {
        let x = &xf[pi];
        if alpha[pi] < 0.5 || x.scale <= 0.0 {
            continue;
        }
        let c = x.point(part.center);
        let r = part.radius * x.scale;
        let (u, v) = (dot(c, right) - origin[0], dot(c, up) - origin[1]);
        if u + r < 0.0 || v + r < 0.0 || u - r > 2.0 * radius || v - r > 2.0 * radius {
            continue;
        }
        if part.tri_mat.iter().all(|&m| scene.mats[m as usize].alpha < 0.5) {
            continue;
        }
        pts.clear();
        pts.extend(part.pos.iter().map(|&p| map.project(x.point(p))));
        for (ti, tri) in pts.chunks_exact(3).enumerate() {
            if scene.mats[part.tri_mat[ti] as usize].alpha < 0.5 {
                continue;
            }
            raster_depth(&mut map, [tri[0], tri[1], tri[2]]);
        }
    }
    map
}

impl ShadowMap {
    #[inline]
    fn project(&self, p: V3) -> [f32; 3] {
        [
            (dot(p, self.right) - self.origin[0]) / self.texel,
            (dot(p, self.up) - self.origin[1]) / self.texel,
            dot(p, self.along),
        ]
    }

    /// Fraction of light reaching `p` (normal `n`), 3x3 percentage-closer filtered.
    pub fn lit(&self, p: V3, n: V3) -> f32 {
        let q = self.project(add(p, scale(n, 1.5 * self.texel)));
        let (x, y) = (q[0] - 0.5, q[1] - 0.5);
        if x < 0.0 || y < 0.0 || x >= (self.size - 1) as f32 || y >= (self.size - 1) as f32 {
            return 1.0;
        }
        let bias = self.texel * 1.0;
        let (x0, y0) = (x as usize, y as usize);
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let s = self.size;
        let mut acc = 0.0;
        // Bilinear PCF over a 3x3 footprint.
        let tap = |xx: usize, yy: usize| -> f32 {
            let xx = xx.min(s - 1);
            let yy = yy.min(s - 1);
            if q[2] - bias > self.depth[yy * s + xx] { 0.0 } else { 1.0 }
        };
        let mut grid = [[0.0f32; 4]; 4];
        for (j, row) in grid.iter_mut().enumerate() {
            for (i, v) in row.iter_mut().enumerate() {
                *v = tap((x0 + i).saturating_sub(1), (y0 + j).saturating_sub(1));
            }
        }
        for j in 0..3 {
            for i in 0..3 {
                let a = grid[j][i] + (grid[j][i + 1] - grid[j][i]) * fx;
                let b = grid[j + 1][i] + (grid[j + 1][i + 1] - grid[j + 1][i]) * fx;
                acc += a + (b - a) * fy;
            }
        }
        acc / 9.0
    }
}

fn raster_depth(m: &mut ShadowMap, p: [[f32; 3]; 3]) {
    let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
    if area.abs() < 1e-12 {
        return;
    }
    let inv = 1.0 / area;
    let s = m.size as isize;
    let x0 = (p.iter().map(|v| v[0]).fold(f32::MAX, f32::min).floor() as isize).max(0);
    let x1 = (p.iter().map(|v| v[0]).fold(f32::MIN, f32::max).ceil() as isize).min(s - 1);
    let y0 = (p.iter().map(|v| v[1]).fold(f32::MAX, f32::min).floor() as isize).max(0);
    let y1 = (p.iter().map(|v| v[1]).fold(f32::MIN, f32::max).ceil() as isize).min(s - 1);
    let edge = |a: [f32; 3], c: [f32; 3], x: f32, y: f32| (c[0] - a[0]) * (y - a[1]) - (c[1] - a[1]) * (x - a[0]);
    for y in y0..=y1 {
        let py = y as f32 + 0.5;
        for x in x0..=x1 {
            let px = x as f32 + 0.5;
            let w0 = edge(p[1], p[2], px, py) * inv;
            let w1 = edge(p[2], p[0], px, py) * inv;
            let w2 = 1.0 - w0 - w1;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let d = w0 * p[0][2] + w1 * p[1][2] + w2 * p[2][2];
            let i = y as usize * m.size + x as usize;
            if d < m.depth[i] {
                m.depth[i] = d;
            }
        }
    }
}

/// Surface inputs for [`shade`], in linear RGB.
pub struct Surface {
    pub base: V3,
    pub metallic: f32,
    pub roughness: f32,
    pub ao: f32,
}

/// Principled-style direct light: Lambert diffuse plus GGX specular, and a flat ambient term.
pub fn shade(s: &Surface, p: V3, n: V3, v: V3, lights: &[FrameLight], ambient: V3) -> V3 {
    let f0 = add(scale([0.04; 3], 1.0 - s.metallic), scale(s.base, s.metallic));
    let diff = scale(s.base, (1.0 - s.metallic) / std::f32::consts::PI);
    let a = (s.roughness * s.roughness).max(0.002);
    let a2 = a * a;
    let nv = dot(n, v).max(1e-4);
    let mut col = add(mul(scale(s.base, 1.0 - s.metallic), ambient), mul(f0, scale(ambient, 0.5)));
    col = scale(col, s.ao);
    for l in lights {
        let (ldir, rgb) = if l.point {
            let d = sub(l.vec, p);
            let r2 = dot(d, d).max(1e-4);
            (scale(d, 1.0 / r2.sqrt()), scale(l.rgb, 1.0 / r2))
        } else {
            (l.vec, l.rgb)
        };
        let nl = dot(n, ldir);
        if nl <= 0.0 {
            continue;
        }
        let vis = l.shadow.as_ref().map_or(1.0, |m| m.lit(p, n));
        if vis <= 0.0 {
            continue;
        }
        let h = norm(add(ldir, v));
        let nh = dot(n, h).max(0.0);
        let vh = dot(v, h).max(0.0);
        let dd = nh * nh * (a2 - 1.0) + 1.0;
        let d = a2 / (std::f32::consts::PI * dd * dd);
        let k = a * 0.5;
        let g = (nl / (nl * (1.0 - k) + k)) * (nv / (nv * (1.0 - k) + k));
        let fw = (1.0 - vh).powi(5);
        let f = add(scale(f0, 1.0 - fw), [fw; 3]);
        let spec = scale(f, d * g / (4.0 * nl * nv).max(1e-4));
        let kd = 1.0 - (f[0] + f[1] + f[2]) / 3.0;
        let brdf = add(scale(diff, kd), spec);
        col = add(col, scale(mul(brdf, rgb), nl * vis));
    }
    col
}
