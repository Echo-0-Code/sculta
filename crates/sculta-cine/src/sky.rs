//! The world behind the scene: a colour, an equirectangular image and noise
//! nebulae baked once into a cube map, plus stars splatted as points each frame.

use crate::math::{add, norm, scale, V3};
use crate::shot::World;
use crate::srgb_to_linear;
use std::path::Path;

/// Cube map face resolution for the baked background.
const FACE: usize = 512;

pub struct Sky {
    /// Six faces (+X, -X, +Y, -Y, +Z, -Z) of linear RGB.
    faces: Vec<V3>,
    pub ambient: V3,
    /// Unit direction and linear brightness.
    pub stars: Vec<(V3, f32)>,
}

/// An 8-bit or 16-bit PNG decoded to linear RGB (sRGB unless `linear`).
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub px: Vec<V3>,
}

pub fn read_png(path: &Path, linear: bool) -> Result<Image, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut dec = png::Decoder::new(std::io::BufReader::new(file));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().map_err(|e| format!("{}: {e}", path.display()))?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("png too large")?];
    let info = reader.next_frame(&mut buf).map_err(|e| format!("{}: {e}", path.display()))?;
    let ch = info.color_type.samples();
    let (w, h) = (info.width as usize, info.height as usize);
    let lut: Vec<f32> = (0..256).map(|v| {
        let c = v as f32 / 255.0;
        if linear { c } else { srgb_to_linear(c) }
    }).collect();
    let px = buf[..w * h * ch]
        .chunks_exact(ch)
        .map(|p| match ch {
            1 | 2 => [lut[p[0] as usize]; 3],
            _ => [lut[p[0] as usize], lut[p[1] as usize], lut[p[2] as usize]],
        })
        .collect();
    Ok(Image { w, h, px })
}

fn hash(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

fn hash3(i: i32, j: i32, k: i32, seed: u32) -> f32 {
    let h = hash((i as u32).wrapping_mul(73_856_093) ^ (j as u32).wrapping_mul(19_349_663)
        ^ (k as u32).wrapping_mul(83_492_791) ^ seed.wrapping_mul(0x9e37_79b9));
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// Smooth value noise in 0..1.
fn value_noise(p: V3, seed: u32) -> f32 {
    let f = p.map(f32::floor);
    let (i, j, k) = (f[0] as i32, f[1] as i32, f[2] as i32);
    let t = [p[0] - f[0], p[1] - f[1], p[2] - f[2]].map(|t| t * t * (3.0 - 2.0 * t));
    let mut acc = 0.0;
    for c in 0..8 {
        let (dx, dy, dz) = (c & 1, (c >> 1) & 1, (c >> 2) & 1);
        let w = (if dx == 1 { t[0] } else { 1.0 - t[0] })
            * (if dy == 1 { t[1] } else { 1.0 - t[1] })
            * (if dz == 1 { t[2] } else { 1.0 - t[2] });
        acc += w * hash3(i + dx, j + dy, k + dz, seed);
    }
    acc
}

/// Fractal noise in roughly 0..1, centred near 0.5.
pub fn fbm(p: V3, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut norm_sum, mut q) = (0.0, 1.0, 0.0, p);
    for o in 0..octaves.max(1) {
        sum += amp * value_noise(q, seed.wrapping_add(o));
        norm_sum += amp;
        amp *= 0.55;
        q = scale(q, 2.03);
    }
    sum / norm_sum
}

fn face_dir(face: usize, u: f32, v: f32) -> V3 {
    // u, v in -1..1
    norm(match face {
        0 => [1.0, -v, -u],
        1 => [-1.0, -v, u],
        2 => [u, 1.0, v],
        3 => [u, -1.0, -v],
        4 => [u, -v, 1.0],
        _ => [-u, -v, -1.0],
    })
}

fn dir_face(d: V3) -> (usize, f32, f32) {
    let a = d.map(f32::abs);
    if a[0] >= a[1] && a[0] >= a[2] {
        if d[0] > 0.0 { (0, -d[2] / a[0], -d[1] / a[0]) } else { (1, d[2] / a[0], -d[1] / a[0]) }
    } else if a[1] >= a[2] {
        if d[1] > 0.0 { (2, d[0] / a[1], d[2] / a[1]) } else { (3, d[0] / a[1], -d[2] / a[1]) }
    } else if d[2] > 0.0 {
        (4, d[0] / a[2], -d[1] / a[2])
    } else {
        (5, -d[0] / a[2], -d[1] / a[2])
    }
}

fn sample_equirect(img: &Image, d: V3) -> V3 {
    let u = 0.5 + d[1].atan2(d[0]) / std::f32::consts::TAU;
    let v = 0.5 - d[2].clamp(-1.0, 1.0).asin() / std::f32::consts::PI;
    let x = ((u * img.w as f32) as usize).min(img.w - 1);
    let y = ((v * img.h as f32) as usize).min(img.h - 1);
    img.px[y * img.w + x]
}

impl Sky {
    pub fn flat(color: V3) -> Sky {
        Sky { faces: vec![color], ambient: color, stars: Vec::new() }
    }

    /// The sky as it is on frame `f0`; keyed `color` and `ambient` are applied per frame by the renderer.
    pub fn build(world: &World, fallback: V3, root: &Path, f0: f32) -> Result<Sky, String> {
        let base = world.color.as_ref().map_or(fallback, |c| c.at(f0).map(srgb_to_linear));
        let img = world.image.as_ref().map(|p| read_png(&root.join(p), false)).transpose()?;
        let mut sky = if img.is_none() && world.nebula.is_empty() {
            Sky::flat(scale(base, world.strength))
        } else {
            let mut faces = vec![[0.0; 3]; 6 * FACE * FACE];
            std::thread::scope(|s| {
                for (face, chunk) in faces.chunks_mut(FACE * FACE).enumerate() {
                    let img = img.as_ref();
                    s.spawn(move || {
                        for (i, px) in chunk.iter_mut().enumerate() {
                            let u = ((i % FACE) as f32 + 0.5) / FACE as f32 * 2.0 - 1.0;
                            let v = ((i / FACE) as f32 + 0.5) / FACE as f32 * 2.0 - 1.0;
                            let d = face_dir(face, u, v);
                            let mut c = img.map_or(base, |im| sample_equirect(im, d));
                            for n in &world.nebula {
                                let f = fbm(scale(add(d, [1.7, 3.1, 0.3]), n.scale), n.octaves, n.seed);
                                let t = ((f - n.ramp[0]) / (n.ramp[1] - n.ramp[0]).max(1e-4)).clamp(0.0, 1.0);
                                c = add(c, scale(n.color, t * t * (3.0 - 2.0 * t)));
                            }
                            *px = scale(c, world.strength);
                        }
                    });
                }
            });
            let mut mean = [0.0f64; 3];
            for c in &faces {
                for k in 0..3 {
                    mean[k] += c[k] as f64;
                }
            }
            let n = faces.len() as f64;
            Sky { faces, ambient: mean.map(|m| (m / n) as f32), stars: Vec::new() }
        };
        if let Some(a) = &world.ambient {
            sky.ambient = a.at(f0);
        }
        if let Some(st) = &world.stars {
            sky.stars = (0..st.count as u32)
                .map(|i| {
                    let r = |k: u32| (hash(i.wrapping_mul(4).wrapping_add(k) ^ st.seed.wrapping_mul(0x51ed_270b)) >> 8) as f32
                        / (1u32 << 24) as f32;
                    let z = 2.0 * r(0) - 1.0;
                    let phi = std::f32::consts::TAU * r(1);
                    let s = (1.0 - z * z).max(0.0).sqrt();
                    // Most stars faint, a few bright.
                    let b = st.brightness * r(2).powf(6.0).max(0.02);
                    ([s * phi.cos(), s * phi.sin(), z], b)
                })
                .collect();
        }
        Ok(sky)
    }

    pub fn sample(&self, d: V3) -> V3 {
        if self.faces.len() == 1 {
            return self.faces[0];
        }
        let (f, u, v) = dir_face(d);
        let x = (((u + 1.0) * 0.5 * FACE as f32 - 0.5).max(0.0)).min(FACE as f32 - 1.001);
        let y = (((v + 1.0) * 0.5 * FACE as f32 - 0.5).max(0.0)).min(FACE as f32 - 1.001);
        let (x0, y0) = (x as usize, y as usize);
        let (tx, ty) = (x - x0 as f32, y - y0 as f32);
        let at = |xx: usize, yy: usize| self.faces[f * FACE * FACE + yy.min(FACE - 1) * FACE + xx.min(FACE - 1)];
        let a = crate::math::lerp(at(x0, y0), at(x0 + 1, y0), tx);
        let b = crate::math::lerp(at(x0, y0 + 1), at(x0 + 1, y0 + 1), tx);
        crate::math::lerp(a, b, ty)
    }
}
