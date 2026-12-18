//! Screen-space and air effects: ambient occlusion from the depth buffer,
//! analytic height fog with glow around point lights, and depth of field.

use crate::light::FrameLight;
use crate::math::{add, cross, dot, lerp, norm, scale, sub, V3};
use crate::shot::Ao;
use crate::{srgb_to_linear, View};

/// Golden angle in radians, for spiral sample patterns.
const GOLDEN: f32 = 2.399_963;

/// Furthest an occlusion sample lies from its pixel, in an image `h` rows high.
pub(crate) fn reach_px(h: usize) -> f32 {
    0.12 * h as f32
}

/// Which rows of a buffer to work out, and where the buffer sits in the frame.
pub(crate) struct Rows {
    pub shade: std::ops::Range<usize>,
    /// Frame row of the buffer's first row.
    pub top: usize,
    pub frame_h: usize,
}

/// Ambient visibility per pixel (1 = open) from reciprocal view depths.
/// `seed` turns the sample pattern so sub-frames average its noise away.
#[expect(clippy::too_many_arguments, reason = "one call site; the inputs are independent")]
pub(crate) fn occlusion(ao: &Ao, inv_z: &[f32], w: usize, h: usize, rows: Rows, view: &View, seed: f32, out: &mut Vec<f32>) {
    out.clear();
    out.resize(w * h, 1.0);
    let n_samples = ao.samples.clamp(1, 64);
    let inv_f = 1.0 / view.focal;
    // View-space x and y per unit depth of each column and row.
    let col: Vec<f32> = (0..w).map(|x| (x as f32 + 0.5 - view.cx) * inv_f).collect();
    let row: Vec<f32> = (0..h).map(|y| (view.cy - y as f32 - 0.5) * inv_f).collect();
    // View-space position (x right, y up, z forward) of a covered pixel.
    let pos = |x: usize, y: usize| -> Option<V3> {
        let iz = inv_z[y * w + x];
        if iz <= 0.0 {
            return None;
        }
        let z = 1.0 / iz;
        Some([col[x] * z, row[y] * z, z])
    };
    // The spiral before each pixel turns it: direction and distance (0..1) of sample k.
    let spiral: Vec<(f32, f32)> = (0..n_samples)
        .map(|k| {
            let (s, c) = (k as f32 * GOLDEN).sin_cos();
            let r = ((k as f32 + 0.5) / n_samples as f32).sqrt();
            (c * r, s * r)
        })
        .collect();
    let inv_r2 = 1.0 / (ao.radius * ao.radius);
    let gain = ao.strength * 2.5 / n_samples as f32;
    let (wf, hf) = (w as f32, h as f32);
    let max_px = reach_px(rows.frame_h);
    for y in rows.shade {
        for x in 0..w {
            let Some(p) = pos(x, y) else { continue };
            let reach = (view.focal * ao.radius / p[2]).min(max_px);
            if reach < 1.5 {
                continue;
            }
            // Normal from the nearer neighbour on each axis, so edges do not bend it.
            let step = |a: Option<V3>, b: Option<V3>| -> Option<V3> {
                match (a.map(|a| sub(p, a)), b.map(|b| sub(b, p))) {
                    (Some(a), Some(b)) => Some(if a[2].abs() < b[2].abs() { a } else { b }),
                    (a, b) => a.or(b),
                }
            };
            let dx = step((x > 0).then(|| pos(x - 1, y)).flatten(), (x + 1 < w).then(|| pos(x + 1, y)).flatten());
            let dy = step((y + 1 < h).then(|| pos(x, y + 1)).flatten(), (y > 0).then(|| pos(x, y - 1)).flatten());
            let (Some(dx), Some(dy)) = (dx, dy) else { continue };
            let mut n = norm(cross(dx, dy));
            if dot(n, p) > 0.0 {
                n = scale(n, -1.0);
            }
            // Interleaved gradient noise.
            let turn = std::f32::consts::TAU * (52.982_918 * (0.067_110_56 * x as f32 + 0.005_837_15 * (y + rows.top) as f32 + seed).fract()).fract();
            let (ts, tc) = turn.sin_cos();
            let (ts, tc) = (ts * reach, tc * reach);
            let (ox, oy) = (x as f32 + 0.5, y as f32 + 0.5);
            let mut occ = 0.0;
            for &(c, s) in &spiral {
                // The spiral's direction turned by `turn` and stretched to `reach`.
                let sx = ox + c * tc - s * ts;
                let sy = oy + s * tc + c * ts;
                if sx < 0.0 || sy < 0.0 || sx >= wf || sy >= hf {
                    continue;
                }
                let (qx, qy) = (sx as usize, sy as usize);
                let iz = inv_z[qy * w + qx];
                if iz <= 0.0 {
                    continue;
                }
                let z = 1.0 / iz;
                let v = [col[qx] * z - p[0], row[qy] * z - p[1], z - p[2]];
                let d2 = dot(v, v);
                if d2 < 1e-10 {
                    continue;
                }
                let above = (dot(n, v) / d2.sqrt() - 0.08).max(0.0);
                occ += above * (1.0 - d2 * inv_r2).max(0.0);
            }
            out[y * w + x] = (1.0 - gain * occ).clamp(0.0, 1.0);
        }
    }
}

/// Fog resolved for one frame.
#[derive(Debug)]
pub(crate) struct FrameFog {
    pub color: V3,
    pub density: f32,
    pub base: f32,
    /// Metres over which the density falls by e; 0 = uniform.
    pub falloff: f32,
    pub start: f32,
    pub sky_distance: f32,
    pub glow: f32,
}

impl FrameFog {
    pub(crate) fn new(fog: &crate::shot::Fog, f: f32) -> Self {
        FrameFog {
            color: fog.color.at(f).map(srgb_to_linear),
            density: fog.density.at(f).max(0.0),
            base: fog.base,
            falloff: fog.falloff,
            start: fog.start,
            sky_distance: fog.sky_distance,
            glow: fog.glow.at(f).max(0.0),
        }
    }

    /// Fraction of light surviving `len` metres from `eye` along the unit `dir`.
    pub(crate) fn transmittance(&self, eye: V3, dir: V3, len: f32) -> f32 {
        let len = (len - self.start).max(0.0);
        if len <= 0.0 || self.density <= 0.0 {
            return 1.0;
        }
        let tau = if self.falloff <= 0.0 {
            self.density * len
        } else {
            let z0 = eye[2] + dir[2] * self.start;
            let at_start = self.density * (-(z0 - self.base) / self.falloff).min(30.0).exp();
            let k = dir[2] / self.falloff;
            if (k * len).abs() < 1e-3 {
                at_start * len
            } else {
                at_start * (1.0 - (-k * len).min(30.0).exp()) / k
            }
        };
        (-tau).exp()
    }

    /// `col`, seen through `len` metres of fog.
    pub(crate) fn apply(&self, col: V3, eye: V3, dir: V3, len: f32) -> V3 {
        lerp(self.color, col, self.transmittance(eye, dir, len))
    }

    /// Light the point lamps scatter into the ray: the integral of 1/r^2 along it.
    pub(crate) fn halo(&self, eye: V3, dir: V3, len: f32, lights: &[FrameLight]) -> V3 {
        let mut out = [0.0; 3];
        if self.glow <= 0.0 {
            return out;
        }
        // Round halos are for lamps that shine every way; a spot's beam would need its cone.
        for l in lights.iter().filter(|l| l.point && l.cone.is_none()) {
            let d = sub(l.vec, eye);
            let along = dot(d, dir);
            let off = (dot(d, d) - along * along).max(0.04).sqrt();
            let integral = (((len - along) / off).atan() + (along / off).atan()) / off;
            out = add(out, scale(l.rgb, self.glow * integral.max(0.0)));
        }
        out
    }
}

/// Blur what is off the focal plane. `focus` is the distance in focus and
/// `aperture` the lens opening's diameter, both in metres.
#[expect(clippy::too_many_arguments, reason = "one call site; the inputs are independent")]
pub(crate) fn depth_of_field(hdr: &mut [V3], inv_z: &[f32], w: usize, h: usize, focal: f32, focus: f32, aperture: f32, scratch: &mut Vec<V3>) {
    if aperture <= 0.0 || focus <= 0.0 {
        return;
    }
    let max_coc = 0.025 * h as f32;
    // Blur radius in pixels; empty pixels are infinitely far.
    let coc: Vec<f32> = inv_z.iter().map(|&iz| (0.5 * focal * aperture * (1.0 / focus - iz).abs()).min(max_coc)).collect();
    // Widest blur near each tile, so sharp pixels beside a blurred one still gather it.
    let tile = max_coc.ceil().max(1.0) as usize;
    let (tw, th) = (w.div_ceil(tile), h.div_ceil(tile));
    let mut peak = vec![0.0f32; tw * th];
    for y in 0..h {
        for x in 0..w {
            let t = &mut peak[(y / tile) * tw + x / tile];
            *t = t.max(coc[y * w + x]);
        }
    }
    scratch.clear();
    scratch.extend_from_slice(hdr);
    const N: usize = 48;
    let taps: [(f32, f32, f32); N] = std::array::from_fn(|k| {
        let r = ((k as f32 + 0.5) / N as f32).sqrt();
        let (s, c) = (k as f32 * GOLDEN).sin_cos();
        (c * r, s * r, r)
    });
    for y in 0..h {
        for x in 0..w {
            let (tx, ty) = (x / tile, y / tile);
            let mut reach = 0.0f32;
            for j in ty.saturating_sub(1)..(ty + 2).min(th) {
                for i in tx.saturating_sub(1)..(tx + 2).min(tw) {
                    reach = reach.max(peak[j * tw + i]);
                }
            }
            if reach < 0.6 {
                continue;
            }
            let i = y * w + x;
            let (mut acc, mut sum) = (scratch[i], 1.0f32);
            for &(ox, oy, r) in &taps {
                let sx = (x as f32 + 0.5 + ox * reach).clamp(0.0, w as f32 - 1.0) as usize;
                let sy = (y as f32 + 0.5 + oy * reach).clamp(0.0, h as f32 - 1.0) as usize;
                let q = sy * w + sx;
                // What lies behind cannot spill further than this pixel's own blur.
                let spread = if inv_z[q] < inv_z[i] { coc[q].min(coc[i]) } else { coc[q] };
                let weight = (spread - r * reach + 0.5).clamp(0.0, 1.0);
                // Samples the disc does not reach count as more of what is there.
                let c = lerp(scale(acc, 1.0 / sum), scratch[q], weight);
                acc = add(acc, c);
                sum += 1.0;
            }
            hdr[i] = scale(acc, 1.0 / sum);
        }
    }
}
