//! Bounced light worked out ahead for a photoreal frame, per patch of surface and per
//! box of haze, so that a path can end at its second bounce instead of its twelfth.
//!
//! Only light that has bounced already is kept: it changes slowly from place to place.
//! What comes straight from lamps, the sky and glowing things is looked for at the very
//! spot, and nothing seen by eye or in a mirror is read from here.
//!
//! Each pass gathers light at every patch by paths that end in the pass before, so each
//! adds a bounce. A patch's paths depend on the patch alone: threads and frames agree.

use crate::math::{add, dot, len, scale, sub, V3};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Patches at most; they grow until there are no more than this.
const PATCHES: usize = 16_000;
const BOXES: usize = 6_000;
/// Spots per patch and box that light is gathered at.
const SPOTS: usize = 8;

/// A spot to gather light at: a point just off a surface and the surface's normal.
pub(crate) type Spot = (V3, V3);

/// How patches are laid out: their size grows with the distance from the camera.
#[derive(Clone, Copy)]
struct Layout {
    eye: V3,
    /// Nearer than this, patches are all `size` wide.
    near: f32,
    size: f32,
}

impl Layout {
    fn width(&self, p: V3) -> (u32, f32) {
        let level = (len(sub(p, self.eye)) / self.near).max(1.0).log2().min(15.0) as u32;
        (level, self.size * (1u32 << level) as f32)
    }

    /// A patch's name: its box, its size and which of six ways it faces.
    fn key(&self, p: V3, n: V3) -> u64 {
        let (level, width) = self.width(p);
        let at = |k: usize| ((p[k] / width).floor() as i64 as u64) & 0x7_ffff;
        let k = if n[0].abs() > n[1].abs() && n[0].abs() > n[2].abs() { 0 } else if n[1].abs() > n[2].abs() { 1 } else { 2 };
        let side = 2 * k as u64 + u64::from(n[k] < 0.0);
        // Never 0, which marks a free place in the table.
        1 + (at(0) | at(1) << 19 | at(2) << 38 | u64::from(level) << 57 | side << 61) % (u64::MAX - 1)
    }
}

/// Haze, cut into boxes.
struct Air {
    lo: V3,
    /// Boxes per metre and in all.
    per: V3,
    n: [usize; 3],
    spots: Vec<Vec<V3>>,
    /// Light arriving evenly, and per channel the way it leans.
    light: Vec<(V3, [V3; 3])>,
}

pub(crate) struct Cache {
    layout: Layout,
    /// Open addressing: a patch's name and its place in `light`.
    table: Vec<(u64, u32)>,
    spots: Vec<Vec<Spot>>,
    light: Vec<V3>,
    air: Option<Air>,
}

fn slot(key: u64, table: usize) -> usize {
    (key.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 20) as usize & (table - 1)
}

impl Cache {
    /// Patches for the surfaces at `spots`, as seen from `eye`, and boxes for the haze between `air`'s corners.
    /// `open` tells whether a point is outside of everything solid.
    pub fn new(eye: V3, spots: &[Spot], air: Option<(V3, V3)>, open: impl Fn(V3, usize) -> bool) -> Option<Cache> {
        let mut far: Vec<f32> = spots.iter().map(|s| len(sub(s.0, eye))).collect();
        far.sort_by(f32::total_cmp);
        let near = far.get(far.len() / 2)?.max(1e-3);
        let mut layout = Layout { eye, near, size: 0.03 * near };
        let mut named: Vec<(u64, usize)>;
        let count = loop {
            named = spots.iter().enumerate().map(|(i, s)| (layout.key(s.0, s.1), i)).collect();
            named.sort_unstable();
            let count = named.chunk_by(|a, b| a.0 == b.0).count();
            if count <= PATCHES {
                break count;
            }
            layout.size *= 1.2;
        };
        let mut table = vec![(0u64, 0u32); (2 * count + 1).next_power_of_two()];
        let mut out = Vec::with_capacity(count);
        for (i, group) in named.chunk_by(|a, b| a.0 == b.0).enumerate() {
            let mut at = slot(group[0].0, table.len());
            while table[at].0 != 0 {
                at = (at + 1) & (table.len() - 1);
            }
            table[at] = (group[0].0, i as u32);
            // Spread over the group.
            let n = group.len().min(SPOTS);
            out.push((0..n).map(|k| spots[group[k * group.len() / n].1]).collect());
        }
        let air = air.map(|(lo, hi)| {
            let size = sub(hi, lo).map(|s| s.max(1e-6));
            let mut width = 1.5 * layout.size;
            let n = loop {
                let n = size.map(|s| ((s / width).ceil() as usize).max(1));
                if n[0] * n[1] * n[2] <= BOXES {
                    break n;
                }
                width *= 1.1;
            };
            let per = [0, 1, 2].map(|k| n[k] as f32 / size[k]);
            let spots: Vec<Vec<V3>> = (0..n[0] * n[1] * n[2])
                .map(|i| {
                    let at = [i % n[0], i / n[0] % n[1], i / (n[0] * n[1])];
                    // An even spread within the box (the R3 sequence).
                    (1..=SPOTS)
                        .map(|k| [0, 1, 2].map(|c| lo[c] + (at[c] as f32 + (k as f32 * [0.819_172_5, 0.671_043_6, 0.549_700_5][c]).fract()) / per[c]))
                        .enumerate()
                        .filter_map(|(k, p)| open(p, i * SPOTS + k).then_some(p))
                        .collect()
                })
                .collect();
            Air { lo, per, n, light: vec![Default::default(); spots.len()], spots }
        });
        Some(Cache { layout, table, light: vec![[0.0; 3]; count], spots: out, air })
    }

    /// Width of a patch at `p`.
    pub fn width(&self, p: V3) -> f32 {
        self.layout.width(p).1
    }

    /// Mean bounced light arriving at the surface around `p`, if anything is known there.
    /// `jitter` smooths over the borders between patches.
    pub fn surface(&self, p: V3, n: V3, jitter: V3) -> Option<V3> {
        let j = scale(jitter, self.width(p));
        let j = sub(j, scale(n, dot(n, j)));
        self.find(self.layout.key(add(p, j), n)).or_else(|| self.find(self.layout.key(p, n))).map(|i| self.light[i])
    }

    fn find(&self, key: u64) -> Option<usize> {
        let mut at = slot(key, self.table.len());
        loop {
            match self.table[at] {
                (k, i) if k == key => return Some(i as usize),
                (0, _) => return None,
                _ => at = (at + 1) & (self.table.len() - 1),
            }
        }
    }

    /// Bounced light that haze at `p` turns into the way of a path going along `d`,
    /// where `g` is how much the haze scatters forwards.
    pub fn haze(&self, p: V3, d: V3, g: f32) -> Option<V3> {
        let a = self.air.as_ref()?;
        let at = [0, 1, 2].map(|k| ((p[k] - a.lo[k]) * a.per[k] - 0.5).clamp(0.0, (a.n[k] - 1) as f32));
        let i = at.map(|x| x as usize);
        let f = [0, 1, 2].map(|k| at[k] - i[k] as f32);
        let (mut col, mut total) = ([0.0f32; 3], 0.0f32);
        for c in 0..8usize {
            let o = [c & 1, c >> 1 & 1, c >> 2];
            let w: f32 = (0..3).map(|k| if o[k] == 1 { f[k] } else { 1.0 - f[k] }).product();
            if w <= 0.0 {
                continue;
            }
            let j = [0, 1, 2].map(|k| (i[k] + o[k]).min(a.n[k] - 1));
            let j = j[0] + a.n[0] * (j[1] + a.n[1] * j[2]);
            // Boxes inside of things know nothing.
            if !a.spots[j].is_empty() {
                let (even, lean) = &a.light[j];
                col = add(col, scale([0, 1, 2].map(|k| even[k] + g * dot(lean[k], d)), w));
                total += w;
            }
        }
        (total > 1e-3).then(|| col.map(|c| (c / total).max(0.0)))
    }

    /// Gather light everywhere once more, along `paths` paths each. `surface` and `haze` follow
    /// one path from a spot, given its number and seed; `haze` also says which way it went.
    /// They may read the cache as the pass before left it; put the result in with [`Cache::set`].
    pub fn gather(&self, paths: usize, threads: usize, surface: impl Fn(Spot, u32, u32) -> V3 + Sync, haze: impl Fn(V3, u32, u32) -> (V3, V3) + Sync) -> Light {
        let one = 1.0 / paths as f32;
        let light = share_out(self.spots.len(), threads, |i| {
            let spots = &self.spots[i];
            scale((0..paths).fold([0.0; 3], |s, k| add(s, surface(spots[k % spots.len()], k as u32, i as u32))), one)
        });
        let boxes = self.air.as_ref().map_or(&[][..], |a| &a.spots);
        let air = share_out(boxes.len(), threads, |i| {
            let spots = &boxes[i];
            let (mut even, mut lean) = ([0.0; 3], [[0.0; 3]; 3]);
            for k in 0..if spots.is_empty() { 0 } else { paths } {
                let (l, d) = haze(spots[k % spots.len()], k as u32, (self.spots.len() + i) as u32);
                even = add(even, l);
                for c in 0..3 {
                    lean[c] = add(lean[c], scale(d, 3.0 * l[c]));
                }
            }
            (scale(even, one), lean.map(|l| scale(l, one)))
        });
        Light(light, air)
    }

    pub fn set(&mut self, light: Light) {
        self.light = light.0;
        if let Some(a) = &mut self.air {
            a.light = light.1;
        }
    }
}

/// What a pass found: for patches, then for boxes of haze.
pub(crate) struct Light(Vec<V3>, Vec<(V3, [V3; 3])>);

/// `job(0..n)` over the threads, in order.
pub(crate) fn share_out<T: Send>(n: usize, threads: usize, job: impl Fn(usize) -> T + Sync) -> Vec<T> {
    const RUN: usize = 64;
    let next = AtomicUsize::new(0);
    let work = || {
        let mut out = Vec::new();
        loop {
            let from = next.fetch_add(RUN, Ordering::Relaxed);
            if from >= n {
                return out;
            }
            out.push((from, (from..(from + RUN).min(n)).map(&job).collect::<Vec<T>>()));
        }
    };
    let mut all = std::thread::scope(|s| {
        let others: Vec<_> = (1..threads).map(|_| s.spawn(work)).collect();
        let mut all = work();
        all.extend(others.into_iter().flat_map(|h| h.join().expect("gathering light does not panic")));
        all
    });
    all.sort_unstable_by_key(|r| r.0);
    all.into_iter().flat_map(|r| r.1).collect()
}
