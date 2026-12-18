//! HDR post-processing: bloom, lens effects, exposure, view transforms (AgX or
//! Standard) and film grain.

use crate::math::V3;
use crate::shot::Post;

/// Add a soft glow around values above `threshold`: a half-resolution
/// mip pyramid of the bright pass, blurred and summed back up.
pub fn bloom(hdr: &mut [V3], w: usize, h: usize, post: &Post, scratch: &mut Vec<Vec<V3>>) {
    let Some(b) = &post.bloom else { return };
    if b.strength <= 0.0 {
        return;
    }
    // Level 0: half resolution bright pass.
    let mut dims = vec![((w / 2).max(1), (h / 2).max(1))];
    for _ in 1..b.levels.max(1) {
        let (lw, lh) = dims[dims.len() - 1];
        if lw < 4 || lh < 4 {
            break;
        }
        dims.push((lw / 2, lh / 2));
    }
    scratch.resize_with(dims.len() + 1, Vec::new);
    {
        let (lw, lh) = dims[0];
        let l0 = &mut scratch[0];
        l0.clear();
        l0.resize(lw * lh, [0.0; 3]);
        for y in 0..lh {
            for x in 0..lw {
                let mut acc = [0.0; 3];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let c = hdr[(2 * y + dy).min(h - 1) * w + (2 * x + dx).min(w - 1)];
                    let m = c[0].max(c[1]).max(c[2]);
                    // Soft knee so the glow fades in rather than switching on.
                    let knee = b.threshold * 0.5;
                    let s = (m - b.threshold + knee).clamp(0.0, 2.0 * knee);
                    let s = (s * s / (4.0 * knee + 1e-5)).max(m - b.threshold);
                    let k = if m > 1e-5 { s.max(0.0) / m } else { 0.0 };
                    for i in 0..3 {
                        acc[i] += 0.25 * c[i] * k;
                    }
                }
                l0[y * lw + x] = acc;
            }
        }
    }
    for li in 1..dims.len() {
        let (pw, ph) = dims[li - 1];
        let (lw, lh) = dims[li];
        let (prev, rest) = scratch.split_at_mut(li);
        let src = &prev[li - 1];
        let dst = &mut rest[0];
        dst.clear();
        dst.resize(lw * lh, [0.0; 3]);
        for y in 0..lh {
            for x in 0..lw {
                let mut acc = [0.0; 3];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let c = src[(2 * y + dy).min(ph - 1) * pw + (2 * x + dx).min(pw - 1)];
                    for i in 0..3 {
                        acc[i] += 0.25 * c[i];
                    }
                }
                dst[y * lw + x] = acc;
            }
        }
    }
    // Blur every level, then fold each into the one above, coarse to fine.
    let tmp_i = dims.len();
    for (li, &(lw, lh)) in dims.iter().enumerate() {
        let (lv, rest) = scratch.split_at_mut(tmp_i);
        blur(&mut lv[li], &mut rest[0], lw, lh);
    }
    for li in (1..dims.len()).rev() {
        let (lw, lh) = dims[li];
        let (pw, ph) = dims[li - 1];
        let (lo, hi) = scratch.split_at_mut(li);
        let (src, dst) = (&hi[0], &mut lo[li - 1]);
        for y in 0..ph {
            for x in 0..pw {
                let c = sample(src, lw, lh, (x as f32 + 0.5) * lw as f32 / pw as f32, (y as f32 + 0.5) * lh as f32 / ph as f32);
                let d = &mut dst[y * pw + x];
                for i in 0..3 {
                    d[i] += c[i];
                }
            }
        }
    }
    let (lw, lh) = dims[0];
    let norm = b.strength / dims.len() as f32;
    let g = &scratch[0];
    for y in 0..h {
        for x in 0..w {
            let c = sample(g, lw, lh, (x as f32 + 0.5) * 0.5, (y as f32 + 0.5) * 0.5);
            let d = &mut hdr[y * w + x];
            for i in 0..3 {
                d[i] += c[i] * norm * b.tint[i];
            }
        }
    }
}

fn sample(img: &[V3], w: usize, h: usize, x: f32, y: f32) -> V3 {
    let x = (x - 0.5).clamp(0.0, (w - 1) as f32);
    let y = (y - 0.5).clamp(0.0, (h - 1) as f32);
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let a = crate::math::lerp(img[y0 * w + x0], img[y0 * w + x1], fx);
    let b = crate::math::lerp(img[y1 * w + x0], img[y1 * w + x1], fx);
    crate::math::lerp(a, b, fy)
}

/// Separable 9-tap binomial blur.
fn blur(img: &mut [V3], tmp: &mut Vec<V3>, w: usize, h: usize) {
    const K: [f32; 9] = [1.0, 8.0, 28.0, 56.0, 70.0, 56.0, 28.0, 8.0, 1.0];
    const S: f32 = 256.0;
    tmp.clear();
    tmp.resize(w * h, [0.0; 3]);
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0.0; 3];
            for (i, k) in K.iter().enumerate() {
                let xx = (x as isize + i as isize - 4).clamp(0, w as isize - 1) as usize;
                let c = img[y * w + xx];
                for j in 0..3 {
                    acc[j] += c[j] * k;
                }
            }
            tmp[y * w + x] = acc.map(|v| v / S);
        }
    }
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0.0; 3];
            for (i, k) in K.iter().enumerate() {
                let yy = (y as isize + i as isize - 4).clamp(0, h as isize - 1) as usize;
                let c = tmp[yy * w + x];
                for j in 0..3 {
                    acc[j] += c[j] * k;
                }
            }
            img[y * w + x] = acc.map(|v| v / S);
        }
    }
}

/// Columns of AgX's inset matrix (Blender's AgX, as fitted by Wrensch).
const AGX_IN: [V3; 3] = [
    [0.842_479_06, 0.042_328_24, 0.042_375_655],
    [0.078_433_6, 0.878_468_6, 0.078_433_6],
    [0.079_223_745, 0.079_166_13, 0.879_143],
];
const AGX_OUT: [V3; 3] = [
    [1.196_879, -0.052_896_85, -0.052_971_635],
    [-0.098_020_88, 1.151_903_1, -0.098_043_45],
    [-0.099_029_74, -0.098_961_18, 1.151_073_7],
];

fn mat_cols(m: &[V3; 3], v: V3) -> V3 {
    let mut o = [0.0; 3];
    for (j, col) in m.iter().enumerate() {
        for i in 0..3 {
            o[i] += col[i] * v[j];
        }
    }
    o
}

/// Linear scene colour to display-linear colour through AgX, with the optional Punchy look.
pub fn agx(c: V3, punchy: bool) -> V3 {
    const MIN_EV: f32 = -12.473_93;
    const MAX_EV: f32 = 4.026_069;
    let v = mat_cols(&AGX_IN, c).map(|x| {
        let x = (x.max(1e-10).log2().clamp(MIN_EV, MAX_EV) - MIN_EV) / (MAX_EV - MIN_EV);
        let x2 = x * x;
        let x4 = x2 * x2;
        15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4 - 6.868 * x2 * x + 0.4298 * x2 + 0.1191 * x - 0.002_32
    });
    let v = if punchy {
        let p = v.map(|x| x.max(0.0).powf(1.35));
        let luma = 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
        p.map(|x| luma + 1.4 * (x - luma))
    } else {
        v
    };
    mat_cols(&AGX_OUT, v).map(|x| x.max(0.0).powf(2.2))
}

/// Scene-linear to 8-bit sRGB through the shot's view transform.
pub fn to_display(c: V3, post: &Post, exposure: f32) -> V3 {
    let e = 2f32.powf(exposure);
    let c = c.map(|x| x * e);
    match post.view.as_str() {
        "agx" => agx(c, post.look == "punchy"),
        _ => c,
    }
}

/// Lens effects on the HDR image at frame `f`: lateral chromatic aberration,
/// then vignetting. Nothing is touched when both are off.
pub fn lens(hdr: &mut [V3], w: usize, h: usize, post: &Post, f: f32, scratch: &mut Vec<V3>) {
    let (ca, vig) = (post.chromatic.at(f), post.vignette.at(f).clamp(0.0, 1.0));
    let (cx, cy) = (0.5 * w as f32, 0.5 * h as f32);
    // Distance from the centre, 1 at the corners.
    let inv_r = 1.0 / cx.hypot(cy);
    if ca != 0.0 {
        scratch.clear();
        scratch.extend_from_slice(hdr);
        // Red is scaled out from the centre and blue in, by `ca` pixels at the corners.
        let k = ca * inv_r;
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let at = |s: f32| sample(scratch, w, h, cx + dx * s, cy + dy * s);
                let (r, b) = (at(1.0 - k)[0], at(1.0 + k)[2]);
                let d = &mut hdr[y * w + x];
                d[0] = r;
                d[2] = b;
            }
        }
    }
    if vig > 0.0 {
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = ((x as f32 + 0.5 - cx) * inv_r, (y as f32 + 0.5 - cy) * inv_r);
                let r2 = dx * dx + dy * dy;
                // Smooth from the centre, 1 - vig at the corners.
                let fall = 1.0 - (1.0 - r2) * (1.0 - r2);
                let k = 1.0 - vig * fall;
                let d = &mut hdr[y * w + x];
                *d = d.map(|v| v * k);
            }
        }
    }
}

/// Film grain for pixel (x, y) of frame `f`, added to a 0..1 display value `v`.
pub struct Grain {
    strength: f32,
    inv_size: f32,
    seed: u32,
}

impl Grain {
    /// The shot's grain at frame `f`, or `None` when it has none.
    pub fn at(post: &Post, f: i32) -> Option<Grain> {
        let strength = post.grain.at(f as f32);
        (strength > 0.0).then(|| Grain {
            strength,
            inv_size: 1.0 / post.grain_size.max(0.25),
            seed: post.grain_seed.wrapping_mul(0x9E37_79B9) ^ (f as u32).wrapping_mul(0x85EB_CA6B),
        })
    }

    /// Roughly unit-variance noise, smooth over `grain_size` pixels.
    fn noise(&self, x: usize, y: usize) -> f32 {
        let (u, v) = (x as f32 * self.inv_size, y as f32 * self.inv_size);
        let (x0, y0) = (u.floor(), v.floor());
        let (fx, fy) = (u - x0, v - y0);
        let at = |i: f32, j: f32| gauss(hash(i as i32 as u32, j as i32 as u32, self.seed));
        let a = at(x0, y0) + (at(x0 + 1.0, y0) - at(x0, y0)) * fx;
        let b = at(x0, y0 + 1.0) + (at(x0 + 1.0, y0 + 1.0) - at(x0, y0 + 1.0)) * fx;
        a + (b - a) * fy
    }

    /// `v` with grain: strongest in the mid-tones, fading towards black and white.
    #[inline]
    pub fn apply(&self, v: V3, x: usize, y: usize) -> V3 {
        let n = self.noise(x, y) * self.strength;
        v.map(|c| {
            let c = c.clamp(0.0, 1.0);
            c + n * (0.25 + 3.0 * c * (1.0 - c))
        })
    }
}

fn hash(x: u32, y: u32, seed: u32) -> u32 {
    let mut h = x.wrapping_mul(0x8DA6_B343) ^ y.wrapping_mul(0xD816_3841) ^ seed.wrapping_mul(0xCB1A_B31F);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// A hash to an approximately normal number (sum of four uniforms, unit variance).
fn gauss(h: u32) -> f32 {
    let s: u32 = (0..4).map(|k| (h >> (8 * k)) & 0xFF).sum();
    (s as f32 - 510.0) / 147.2
}
