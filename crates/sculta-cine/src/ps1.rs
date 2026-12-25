//! The opt-in PS1 look (`"style": "ps1"` or `--ps1`): vertices snapped to the
//! pixel grid, affine texture mapping, and a small picture in dithered low-bit
//! colour, enlarged with hard pixels. Without the style none of this runs.

use crate::shot::Shot;
use crate::Target;
use serde::Deserialize;

/// The `ps1` object of a shot file; every part may be left out.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ps1 {
    /// Size to render at. Given, the frames are `resolution` x `upscale`;
    /// left out, they stay `width` x `height`.
    #[serde(default)]
    pub resolution: Option<[usize; 2]>,
    /// Whole-number enlargement (default: brings the short side near 240, or 1 with `resolution`).
    #[serde(default)]
    pub upscale: Option<usize>,
    /// Grid that projected vertices round to, in rendered pixels; 0 is off.
    #[serde(default = "one")]
    pub snap: f32,
    /// Texture mapping: 0 perspective-correct, 1 affine, between a blend.
    #[serde(default = "one")]
    pub affine: f32,
    /// Bits per colour channel; 8 leaves colour alone.
    #[serde(default = "five")]
    pub color_bits: u32,
    /// The PS1's 4x4 ordered dither.
    #[serde(default = "yes")]
    pub dither: bool,
    /// Where the light from lamps and suns is worked out.
    #[serde(default)]
    pub lighting: Lighting,
}

/// Where the light from lamps and suns, shadows included, is worked out. Textures,
/// vertex colours and emission are per pixel in every case.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lighting {
    /// At each triangle's corners, then blended across it (Gouraud).
    Vertex,
    /// Once at each triangle's centre (flat).
    Face,
    #[default]
    Pixel,
}

fn one() -> f32 {
    1.0
}

fn five() -> u32 {
    5
}

fn yes() -> bool {
    true
}

/// The style resolved against its shot, whose `width` and `height` are then the rendered size.
#[derive(Clone)]
pub struct Retro {
    pub snap: f32,
    pub affine: f32,
    pub color_bits: u32,
    pub dither: bool,
    pub upscale: usize,
    /// Size of the frames written.
    pub out: [usize; 2],
    pub lighting: Lighting,
}

/// `--changed` keys hash this text, so per-pixel lighting is left out of it:
/// frames keyed before there was a choice stay current.
impl std::fmt::Debug for Retro {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Retro { snap, affine, color_bits, dither, upscale, out, lighting } = self;
        let mut s = f.debug_struct("Retro");
        s.field("snap", snap).field("affine", affine).field("color_bits", color_bits).field("dither", dither).field("upscale", upscale).field("out", out);
        if *lighting != Lighting::Pixel {
            s.field("lighting", lighting);
        }
        s.finish()
    }
}

/// Parse a shot file's text. With `"style": "ps1"`, or `force`, set the style up:
/// `samples` 1, `shutter` 0 and nearest textures unless the file sets them, and
/// the shot's size becomes the size to render at.
pub fn parse(text: &str, force: bool) -> Result<Shot, String> {
    let mut shot: Shot = serde_json::from_str(text).map_err(|e| e.to_string())?;
    match shot.style.as_deref() {
        None if !force => return Ok(shot),
        None | Some("ps1") => {}
        Some(other) => return Err(format!("the file asks for style `{other}`, not `ps1`")),
    }
    let file: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if file.get("samples").is_none() {
        shot.samples = 1;
    }
    if file.get("shutter").is_none() {
        shot.shutter = 0.0;
    }
    if file.get("texture_filter").is_none() {
        shot.texture_filter = "nearest".into();
    }
    let set = match &shot.ps1 {
        Some(p) => p.clone(),
        None => serde_json::from_str("{}").map_err(|e| e.to_string())?,
    };
    let size = [shot.width, shot.height];
    let upscale = set.upscale.unwrap_or_else(|| if set.resolution.is_some() { 1 } else { (size[0].min(size[1]) / 240).max(1) });
    if !(1..=64).contains(&upscale) {
        return Err("ps1.upscale must be in 1..=64".into());
    }
    let (render, out) = match set.resolution {
        Some(r) => (r, r.map(|v| v.saturating_mul(upscale))),
        // Round up, then crop: the frames keep the shot's size.
        None => (size.map(|v| v.div_ceil(upscale)), size),
    };
    if out.iter().chain(&render).any(|v| !(1..=8192).contains(v)) {
        return Err("ps1: the rendered and enlarged sizes must each be in 1..=8192".into());
    }
    if !(0.0..=64.0).contains(&set.snap) || !(0.0..=1.0).contains(&set.affine) {
        return Err("ps1.snap must be in 0..=64 and ps1.affine in 0..=1".into());
    }
    if !(1..=8).contains(&set.color_bits) {
        return Err("ps1.color_bits must be in 1..=8".into());
    }
    [shot.width, shot.height] = render;
    shot.style = Some("ps1".into());
    shot.retro = Some(Retro { snap: set.snap, affine: set.affine, color_bits: set.color_bits, dither: set.dither, upscale, out, lighting: set.lighting });
    Ok(shot)
}

/// The PS1 GPU's dither offsets.
const DITHER: [[i32; 4]; 4] = [[-4, 0, -3, 1], [2, -2, 3, -1], [-3, 1, -4, 0], [3, -1, 2, -2]];

impl Retro {
    /// Cut the colours down, then enlarge `rgb` (`w` x `h`) to `out`.
    pub(crate) fn finish(&self, rgb: &mut Vec<u8>, w: usize, h: usize) {
        if self.color_bits < 8 {
            let top = (1u32 << self.color_bits) - 1;
            for (i, px) in rgb.chunks_exact_mut(3).enumerate() {
                // In sixteenths of a level step: a half rounds, the matrix dithers.
                let bias = if self.dither { (2 * DITHER[i / w % 4][i % w % 4] + 9) as u32 } else { 8 };
                for c in px {
                    let level = (u32::from(*c) * top * 16 + bias * 255) / (255 * 16);
                    *c = ((level * 255 + top / 2) / top) as u8;
                }
            }
        }
        let [ow, oh] = self.out;
        if [ow, oh] == [w, h] {
            return;
        }
        let k = self.upscale;
        let mut big = Vec::with_capacity(ow * oh * 3);
        for y in 0..oh {
            let row = &rgb[3 * w * (y / k).min(h - 1)..][..3 * w];
            for x in 0..ow {
                big.extend_from_slice(&row[3 * (x / k).min(w - 1)..][..3]);
            }
        }
        *rgb = big;
    }
}

/// Round a projected corner `[x, y, 1/z]` to the shot's grid. The grid moves with
/// the sub-pixel jitter (`cx`, `cy` are the principal point, `y` in frame rows),
/// so anti-aliasing samples one snapped shape rather than blurring the snap away.
#[inline]
pub(crate) fn snap(shot: &Shot, cx: f32, cy: f32, mut p: [f32; 3]) -> [f32; 3] {
    if let Some(r) = shot.retro.as_ref().filter(|r| r.snap > 0.0) {
        let origin = [cx - 0.5 * shot.width as f32, cy - 0.5 * shot.height as f32];
        for k in 0..2 {
            p[k] = ((p[k] - origin[k]) / r.snap).round() * r.snap + origin[k];
        }
    }
    p
}

/// Call `f(pixel, perspective weights, screen weights, 1/z)` for each pixel centre
/// inside a screen triangle on rows `top..top + h`. Neighbours evaluate a shared
/// edge from the same end, so snapped corners on pixel centres leave no cracks.
/// With `once`, as blending needs, a centre on a shared edge goes to one of its
/// two triangles only (the top-left rule, as `crate::raster_each`).
pub(crate) fn each(w: usize, top: usize, h: usize, p: [[f32; 3]; 3], double_sided: bool, once: bool, mut f: impl FnMut(usize, [f32; 3], [f32; 3], f32)) {
    let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
    if area.abs() < 1e-12 || (area > 0.0 && !double_sided) {
        return;
    }
    let Some((x0, x1)) = crate::centres(p[0][0], p[1][0], p[2][0], w) else { return };
    let Some((y0, y1)) = crate::centres(p[0][1], p[1][1], p[2][1], top + h) else { return };
    let cross = |a: [f32; 3], c: [f32; 3], x: f32, y: f32| (c[0] - a[0]) * (y - a[1]) - (c[1] - a[1]) * (x - a[0]);
    let edge = |a: [f32; 3], c: [f32; 3], x: f32, y: f32| {
        if (a[0], a[1]) <= (c[0], c[1]) { cross(a, c, x, y) } else { -cross(c, a, x, y) }
    };
    let sign = area.signum();
    // Whether each edge keeps the centres lying on it.
    let owns = [(p[1], p[2]), (p[2], p[0]), (p[0], p[1])].map(|(a, c)| {
        let (a, c) = if area > 0.0 { (a, c) } else { (c, a) };
        !once || c[1] < a[1] || (c[1] == a[1] && c[0] > a[0])
    });
    for y in y0.max(top)..=y1 {
        let py = y as f32 + 0.5;
        for x in x0..=x1 {
            let px = x as f32 + 0.5;
            let e = [edge(p[1], p[2], px, py) * sign, edge(p[2], p[0], px, py) * sign, edge(p[0], p[1], px, py) * sign];
            let sum = e[0] + e[1] + e[2];
            if e.iter().zip(owns).any(|(&v, owns)| v < 0.0 || (v == 0.0 && !owns)) || sum <= 0.0 {
                continue;
            }
            let screen = e.map(|v| v / sum);
            let iz = screen[0] * p[0][2] + screen[1] * p[1][2] + screen[2] * p[2][2];
            f((y - top) * w + x, [0, 1, 2].map(|k| screen[k] * p[k][2] / iz), screen, iz);
        }
    }
}

/// `crate::raster` for the PS1 look: watertight, and with a second set of
/// barycentrics, for texture lookups, that leans towards affine. `keep` cuts holes
/// where the image drawn with those is clear.
pub(crate) fn raster(t: &mut Target, p: [[f32; 3]; 3], b: [[f32; 3]; 3], id: u32, double_sided: bool, affine: f32, keep: impl Fn([f32; 3]) -> bool) {
    let (inv_z, ids, bary, uv_bary) = (&mut t.inv_z, &mut t.id, &mut t.bary, &mut t.uv_bary);
    each(t.w, t.top, t.h, p, double_sided, false, |i, q, screen, iz| {
        if iz <= inv_z[i] {
            return;
        }
        // Weights of the screen corners, then of the source triangle.
        let source = |w: [f32; 3]| [0, 1, 2].map(|c| w[0] * b[0][c] + w[1] * b[1][c] + w[2] * b[2][c]);
        let textured = source([0, 1, 2].map(|k| q[k] + affine * (screen[k] - q[k])));
        if !keep(textured) {
            return;
        }
        inv_z[i] = iz;
        ids[i] = id;
        let [_, v1, v2] = source(q);
        bary[i] = [v1, v2];
        uv_bary[i] = [textured[1], textured[2]];
    });
}
