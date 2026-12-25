//! The photoreal style's noise filter: an edge-avoiding wavelet (À-trous) blur, guided
//! by the surfaces' normals and places and by how noisy each pixel measured itself to be.
//!
//! Light on a surface is blurred without the surface's colour, so textures stay sharp,
//! and light straight from lamps apart from bounced light, so shadow edges do too.
//! Bumps are left out as well: each pixel's light is turned into what a smooth surface there
//! would get, blurred along with where it comes from, and turned back. The shadows inside a
//! texture's own depth are kept apart too, and not blurred.

use crate::math::{add, dot, len, mul, norm, scale, sub, V3};
use crate::path::{First, Found};
use crate::View;

/// Direct light, bounced light, everything else, beams in the air, other light in the air.
const LAYERS: usize = 5;

/// What a pixel's paths add up to.
#[derive(Clone, Copy, Default)]
pub(crate) struct Pixel {
    sum: [V3; LAYERS],
    /// Per layer: the sum of squared brightness, then (settled) the variance of the mean.
    var: [f32; LAYERS],
    base: V3,
    /// Where the light of the first two layers comes from, see [`Found::lean`].
    lean: [V3; 2],
    /// How much of them the texture's depth keeps out: brightness, then (settled) the share
    /// that is let in.
    open: [f32; 2],
    /// The normal with bumps and without.
    n: V3,
    smooth: V3,
    /// One over the depth of the first surface; 0 where there is none.
    pub inv_z: f32,
    /// Sum of its squares, then (settled) whether the pixel sees more than one surface.
    inv_z2: f32,
    mixed: bool,
    /// Paths that found a surface with a base colour (settled: their share), any surface, and all.
    based: f32,
    met: f32,
    paths: u32,
}

fn bright(c: V3) -> f32 {
    (c[0] + c[1] + c[2]) / 3.0
}

impl Pixel {
    /// Add a path. Unless they are to be `parted` for the filter, all its light goes in one layer.
    pub fn add(&mut self, found: &Found, air: [V3; 2], first: &First, parted: bool) {
        let layers = if parted {
            [found.direct, found.bounced, found.rest, air[0], air[1]]
        } else {
            let lit = sub(add(found.direct, found.bounced), add(found.hidden[0], found.hidden[1]));
            let lit = mul(lit, first.base.unwrap_or_default());
            [[0.0; 3], [0.0; 3], add(add(lit, found.rest), add(air[0], air[1])), [0.0; 3], [0.0; 3]]
        };
        self.paths += 1;
        // One broken path must not blacken its pixel.
        if !layers.iter().flatten().all(|c| c.is_finite()) {
            return;
        }
        for (k, l) in layers.into_iter().enumerate() {
            self.sum[k] = add(self.sum[k], l);
            self.var[k] += bright(l).powi(2);
        }
        if parted {
            self.open = [0, 1].map(|k| self.open[k] + bright(found.hidden[k]));
        }
        for (sum, l) in self.lean.iter_mut().zip(found.lean) {
            *sum = add(*sum, l);
        }
        if let Some(b) = first.base {
            self.base = add(self.base, b);
            self.based += 1.0;
        }
        if first.inv_z > 0.0 {
            self.n = add(self.n, first.n);
            self.smooth = add(self.smooth, first.smooth);
            self.inv_z += first.inv_z;
            self.inv_z2 += first.inv_z.powi(2);
            self.met += 1.0;
        }
    }

    /// Turn the sums into means.
    pub fn settle(&mut self) {
        let n = self.paths.max(1) as f32;
        for k in 0..LAYERS {
            self.sum[k] = scale(self.sum[k], 1.0 / n);
            // With a single path there is nothing to measure: count it as noisy as it is bright.
            let square = self.var[k] / n;
            self.var[k] = if self.paths > 1 { (square - bright(self.sum[k]).powi(2)).max(0.0) / (n - 1.0) } else { square };
        }
        self.open = [0, 1].map(|k| (1.0 - self.open[k] / n / bright(self.sum[k]).max(1e-20)).clamp(0.0, 1.0));
        self.base = scale(self.base, 1.0 / self.based.max(1.0));
        self.based /= n;
        self.lean = self.lean.map(|l| scale(l, 1.0 / n));
        self.n = scale(self.n, 1.0 / self.met.max(1.0));
        self.smooth = scale(self.smooth, 1.0 / self.met.max(1.0));
        let depth = self.inv_z / self.met.max(1.0);
        let spread = (self.inv_z2 / self.met.max(1.0) - depth * depth).max(0.0).sqrt();
        self.mixed = self.met > 0.0 && (self.met < n || len(self.smooth) < 0.98 || spread > 0.03 * depth);
        // Mostly sky: the sky.
        self.inv_z = if self.met * 2.0 >= n { self.inv_z / self.met } else { 0.0 };
    }
}

/// Where a pixel's surface is, for telling whether a neighbour is on the same one.
#[derive(Clone, Copy)]
struct Place {
    p: V3,
    /// Its normal without bumps, and with.
    n: V3,
    bumped: V3,
    inv_z: f32,
    /// World size of a pixel there.
    size: f32,
}

/// Put the layers in `px`, an image `w` wide, together into `out`, filtered first if asked to.
pub(crate) fn resolve(px: &[Pixel], w: usize, view: &View, filter: bool, threads: usize, out: &mut [V3]) {
    let mut layers: Vec<Option<Vec<V3>>> = vec![None; LAYERS];
    if filter {
        let mut places = vec![Place { p: [0.0; 3], n: [0.0; 3], bumped: [0.0; 3], inv_z: 0.0, size: 0.0 }; px.len()];
        crate::post::par_rows(&mut places, w, threads, |top, rows| {
            for (i, o) in rows.iter_mut().enumerate() {
                let i = i + top * w;
                let a = &px[i];
                if a.inv_z > 0.0 {
                    let z = 1.0 / a.inv_z;
                    let (x, y) = (((i % w) as f32 + 0.5 - view.cx) / view.focal, (view.cy - (i / w) as f32 - 0.5) / view.focal);
                    let p = scale(add(add(scale(view.right, x), scale(view.up, y)), view.fwd), z);
                    *o = Place { p, n: norm(a.smooth), bumped: norm(a.n), inv_z: a.inv_z, size: z / view.focal };
                }
            }
        });
        for (k, layer) in layers.iter_mut().enumerate() {
            if px.iter().any(|p| p.var[k] > 0.0) {
                *layer = Some(if k < 2 { smooth::<7>(px, k, &places, w, threads) } else { smooth::<4>(px, k, &places, w, threads) });
            }
        }
    }
    let at = |k: usize, i: usize| layers[k].as_ref().map_or(px[i].sum[k], |l| l[i]);
    crate::post::par_rows(out, w, threads, |top, rows| {
        for (i, o) in rows.iter_mut().enumerate() {
            let i = i + top * w;
            let lit = add(scale(at(0, i), px[i].open[0]), scale(at(1, i), px[i].open[1]));
            *o = add(mul(lit, px[i].base), add(at(2, i), add(at(3, i), at(4, i))));
        }
    });
}

/// Light with a [`Found::lean`] of `l` on a surface facing `n`. Never quite none, to divide by.
#[inline(always)]
fn facing(l: V3, n: V3) -> f32 {
    dot(l, n).max(0.05 * len(l)).max(1e-20)
}

/// `exp(-x)` to four digits.
#[inline(always)]
fn fade(x: f32) -> f32 {
    1.0 / (1.0 + x * (1.0 + x * (0.48 + x * 0.235)))
}

/// Layer `k`, blurred. Each pixel holds colour, the variance left and, where `N` is 7, the
/// light's lean: that light is blurred as if the surface had no bumps.
fn smooth<const N: usize>(px: &[Pixel], k: usize, places: &[Place], w: usize, threads: usize) -> Vec<V3> {
    let h = px.len() / w;
    let rgb = |q: &[f32; N]| [q[0], q[1], q[2]];
    let mut from: Vec<[f32; N]> = px
        .iter()
        .map(|p| {
            let l = p.lean[k.min(1)];
            let flat = if N == 7 { facing(l, p.smooth) / facing(l, p.n) } else { 1.0 };
            let c = scale(p.sum[k], flat);
            let all = [c[0], c[1], c[2], p.var[k] * flat * flat, l[0], l[1], l[2]];
            std::array::from_fn(|c| all[c])
        })
        .collect();
    let mut to = vec![[0.0f32; N]; px.len()];
    // A few paths can miss a rare bright event altogether and call a dark pixel quiet:
    // take the noise around it for the least it has. Not for direct light and beams, whose edges are real.
    if k != 0 && k != 3 {
        crate::post::par_rows(&mut to, w, threads, |top, rows| {
            for (i, o) in rows.iter_mut().enumerate() {
                let i = i + top * w;
                let (x, y) = (i % w, i / w);
                let (mut sum, mut n) = (0.0, 0.0f32);
                for y in y.saturating_sub(3)..(y + 4).min(h) {
                    for x in x.saturating_sub(3)..(x + 4).min(w) {
                        sum += from[y * w + x][3];
                        n += 1.0;
                    }
                }
                *o = from[i];
                o[3] = o[3].max(sum / n);
                // One spot far brighter than all around it is a stray path, not a picture.
                let mut top = 0.0f32;
                for y in y.saturating_sub(1)..(y + 2).min(h) {
                    for x in x.saturating_sub(1)..(x + 2).min(w) {
                        let q = &from[y * w + x];
                        top = if y * w + x == i { top } else { top.max(bright([q[0], q[1], q[2]])) };
                    }
                }
                let here = bright([o[0], o[1], o[2]]);
                if here > 4.0 * top {
                    let k = 4.0 * top / here;
                    o[..3].iter_mut().for_each(|c| *c *= k);
                }
            }
        });
        std::mem::swap(&mut from, &mut to);
    }
    // Weights by distance in steps, along one axis.
    const BLUR: [f32; 3] = [0.375, 0.25, 0.0625];
    let in_air = k >= 3;
    // Bounced light and light in the air change slowly over the picture; the rest may not.
    let (levels, slack) = match k {
        1 | 4 => (6, 3.0),
        _ => (5, 2.0),
    };
    for level in 0..levels {
        let step = 1isize << level;
        let src = &from;
        crate::post::par_rows(&mut to, w, threads, |top, rows| {
            for (i, o) in rows.iter_mut().enumerate() {
                let i = i + top * w;
                let (x, y) = ((i % w) as isize, (i / w) as isize);
                let near = |dx: isize, dy: isize| {
                    let (x, y) = (x + dx, y + dy);
                    (x >= 0 && y >= 0 && x < w as isize && y < h as isize).then(|| y as usize * w + x as usize)
                };
                // The measured noise is itself noisy: look around for it.
                let (mut var, mut count) = (0.0, 0.0);
                for dy in -1isize..=1 {
                    for dx in -1isize..=1 {
                        if let Some(j) = near(dx, dy) {
                            let g = [0.5, 0.25][dx.unsigned_abs()] * [0.5, 0.25][dy.unsigned_abs()];
                            (var, count) = (var + g * src[j][3], count + g);
                        }
                    }
                }
                let c = src[i];
                let here = bright([c[0], c[1], c[2]]);
                let var = var / count;
                let a = &places[i];
                let (mut all, mut left, mut total) = ([0.0f32; N], 0.0f32, 0.0f32);
                for dy in -2isize..=2 {
                    for dx in -2isize..=2 {
                        let Some(j) = near(dx * step, dy * step) else { continue };
                        let q = src[j];
                        let mut g = BLUR[dx.unsigned_abs()] * BLUR[dy.unsigned_abs()];
                        if j != i {
                            let b = &places[j];
                            // A neighbour's own noise counts too: without it, quiet dark pixels
                            // turn away the bright ones and the picture darkens.
                            let mut apart = (bright([q[0], q[1], q[2]]) - here).abs() / (slack * (var + q[3]).sqrt() + 1e-3 * here + 1e-9);
                            if in_air {
                                // More of it the farther one sees.
                                apart += 10.0 * (a.inv_z - b.inv_z).abs() / a.inv_z.max(b.inv_z).max(1e-9);
                            } else if (a.inv_z > 0.0) != (b.inv_z > 0.0) {
                                continue;
                            }
                            if !in_air {
                                // Half a surface and half the sky is not like either.
                                apart += 12.0 * (px[i].based - px[j].based).abs();
                            }
                            if !in_air && a.inv_z > 0.0 {
                                let off = sub(b.p, a.p);
                                let reach = a.size * step as f32 * ((dx * dx + dy * dy) as f32).sqrt();
                                apart += dot(a.n, off).abs().max(dot(b.n, off).abs()) / (reach + 0.01 * len(off));
                                g *= dot(a.n, b.n).max(0.0).powi(32);
                                if k == 2 {
                                    // Reflections cannot be told from their bumps so easily.
                                    g *= dot(a.bumped, b.bumped).max(0.0).powi(128);
                                }
                            }
                            g *= fade(apart);
                        }
                        for c in 0..N {
                            all[c] += g * q[c];
                        }
                        left += g * g * q[3];
                        total += g;
                    }
                }
                *o = all.map(|c| c / total);
                o[3] = left / (total * total);
            }
        });
        std::mem::swap(&mut from, &mut to);
    }
    if N == 7 {
        crate::post::par_rows(&mut from, w, threads, |top, rows| {
            for (i, o) in rows.iter_mut().enumerate() {
                let (l, p) = ([o[4], o[5], o[6]], &px[i + top * w]);
                let bumped = facing(l, p.n) / facing(l, p.smooth);
                o[..3].iter_mut().for_each(|c| *c *= bumped);
            }
        });
    }
    // A pixel across an edge has no neighbours like it, so the passes above left it as it
    // was. Its light is a blend of what is on both sides: take that from there.
    if !in_air && px.iter().any(|p| p.mixed) {
        let src = &from;
        crate::post::par_rows(&mut to, w, threads, |top, rows| {
            for (i, o) in rows.iter_mut().enumerate() {
                let i = i + top * w;
                *o = src[i];
                // Where the sky shows past an edge, how much of it shows must stay as it is.
                if !px[i].mixed || (k == 2 && px[i].met < px[i].paths as f32) {
                    continue;
                }
                let (x, y) = (i % w, i / w);
                let here = bright([o[0], o[1], o[2]]);
                let (mut col, mut total) = (scale([o[0], o[1], o[2]], 0.05), 0.05);
                for v in y.saturating_sub(2)..(y + 3).min(h) {
                    for u in x.saturating_sub(2)..(x + 3).min(w) {
                        let j = v * w + u;
                        if !px[j].mixed && px[j].based > 0.0 {
                            let share = if k < 2 { px[i].based / px[j].based } else { 1.0 };
                            let q = scale([src[j][0], src[j][1], src[j][2]], share);
                            let apart = (bright(q) - here).abs() / (3.0 * px[i].var[k].max(o[3]).sqrt() + 1e-3 * here + 1e-9);
                            let g = BLUR[x.abs_diff(u)] * BLUR[y.abs_diff(v)] * fade(apart);
                            (col, total) = (add(col, scale(q, g)), total + g);
                        }
                    }
                }
                let col = scale(col, 1.0 / total);
                (o[0], o[1], o[2]) = (col[0], col[1], col[2]);
            }
        });
        return to.iter().map(rgb).collect();
    }
    from.iter().map(rgb).collect()
}
