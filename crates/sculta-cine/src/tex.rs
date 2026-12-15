//! PBR image textures: decoded once into mip chains and sampled with the
//! triangles' UVs (`unwrap()` / glTF `TEXCOORD_0`).

use crate::math::V3;
use crate::sky::{read_png, Image};
use std::path::Path;

/// One texture as a box-filtered mip chain of linear RGB.
pub struct Mipped {
    levels: Vec<Image>,
}

impl Mipped {
    pub fn new(img: Image) -> Mipped {
        let mut levels = vec![img];
        while let Some(prev) = levels.last() {
            if prev.w <= 1 && prev.h <= 1 {
                break;
            }
            let (w, h) = ((prev.w / 2).max(1), (prev.h / 2).max(1));
            let mut px = Vec::with_capacity(w * h);
            for y in 0..h {
                for x in 0..w {
                    let mut acc = [0.0; 3];
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let sx = (2 * x + dx).min(prev.w - 1);
                        let sy = (2 * y + dy).min(prev.h - 1);
                        let c = prev.px[sy * prev.w + sx];
                        for k in 0..3 {
                            acc[k] += 0.25 * c[k];
                        }
                    }
                    px.push(acc);
                }
            }
            levels.push(Image { w, h, px });
        }
        Mipped { levels }
    }

    pub fn width(&self) -> usize {
        self.levels[0].w
    }

    fn bilinear(img: &Image, u: f32, v: f32) -> V3 {
        // Repeat wrap; V up in Sculta UVs, rows top-down in the image.
        let x = (u - u.floor()) * img.w as f32 - 0.5;
        let y = ((1.0 - v) - (1.0 - v).floor()) * img.h as f32 - 0.5;
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let wrap = |i: f32, n: usize| (i as isize).rem_euclid(n as isize) as usize;
        let (x0, y0) = (wrap(x.floor(), img.w), wrap(y.floor(), img.h));
        let (x1, y1) = ((x0 + 1) % img.w, (y0 + 1) % img.h);
        let at = |xx: usize, yy: usize| img.px[yy * img.w + xx];
        let a = crate::math::lerp(at(x0, y0), at(x1, y0), fx);
        let b = crate::math::lerp(at(x0, y1), at(x1, y1), fx);
        crate::math::lerp(a, b, fy)
    }

    /// Sample at `lod` (0 = full resolution), blending the two nearest levels.
    pub fn sample(&self, uv: [f32; 2], lod: f32) -> V3 {
        let max = (self.levels.len() - 1) as f32;
        let lod = lod.clamp(0.0, max);
        let l0 = lod.floor() as usize;
        let c0 = Self::bilinear(&self.levels[l0], uv[0], uv[1]);
        let t = lod - l0 as f32;
        if t < 0.05 || l0 + 1 >= self.levels.len() {
            return c0;
        }
        crate::math::lerp(c0, Self::bilinear(&self.levels[l0 + 1], uv[0], uv[1]), t)
    }
}

/// The maps of one material; any may be missing.
#[derive(Default)]
pub struct PbrMaps {
    pub base: Option<Mipped>,
    pub roughness: Option<Mipped>,
    pub metallic: Option<Mipped>,
    /// Tangent-space normal map (OpenGL convention, +Y up).
    pub normal: Option<Mipped>,
    pub ao: Option<Mipped>,
}

impl PbrMaps {
    /// Read `<dir>/<pattern>` with `{mat}` and `{channel}` substituted, for the
    /// channels `baseColor`, `roughness`, `metallic`, `normal` and `ambientOcclusion`.
    pub fn load(dir: &Path, pattern: &str, mat: &str, with_ao: bool) -> Result<Option<PbrMaps>, String> {
        let path = |ch: &str| dir.join(pattern.replace("{mat}", mat).replace("{channel}", ch));
        let read = |ch: &str, linear: bool| -> Result<Option<Mipped>, String> {
            let p = path(ch);
            if !p.exists() {
                return Ok(None);
            }
            Ok(Some(Mipped::new(read_png(&p, linear)?)))
        };
        let base = read("baseColor", false)?;
        if base.is_none() {
            return Ok(None);
        }
        Ok(Some(PbrMaps {
            base,
            roughness: read("roughness", true)?,
            metallic: read("metallic", true)?,
            normal: read("normal", true)?,
            ao: if with_ao { read("ambientOcclusion", true)? } else { None },
        }))
    }

    pub fn width(&self) -> usize {
        self.base.as_ref().map_or(1, Mipped::width)
    }
}

impl std::fmt::Debug for PbrMaps {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "PbrMaps({}px)", self.width())
    }
}
