//! What light does in a strand of hair: a rough, tinted glass fibre under tilted scales.
//!
//! Light is mirrored off the front (R), shines through (TT), comes back out after one turn
//! inside (TRT), or turns more often; each way out has its own highlight. After Marschner et
//! al., "Light Scattering from Human Hair Fibers" (2003), in the form Chiang et al. give it in
//! "A Practical and Controllable Hair and Fur Model for Production Path Tracing" (2016).

use crate::math::{add, cross, dot, norm, scale, sub, V3};
use std::f32::consts::{PI, TAU};

/// Ways out told apart: R, TT, TRT, and all the rest together.
const WAYS: usize = 4;

/// One hair material, ready to shade with.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fibre {
    ior: f32,
    /// Per way out: how wide the highlight is along the hair.
    along: [f32; WAYS],
    /// How far light is spread around it.
    around: f32,
    /// Sine and cosine of the scales' tilt, twice it and four times it.
    tilt: [(f32, f32); 3],
}

/// Pigment as light absorbed per radius: `melanin` from white (0) to black (1), `redness` its
/// share of the red kind. The numbers are those of Blender's Principled Hair.
pub(crate) fn pigment(melanin: f32, redness: f32) -> V3 {
    let much = -(1.0 - melanin.clamp(0.0, 1.0)).max(1e-4).ln();
    add(scale([0.506, 0.841, 1.653], much * (1.0 - redness)), scale([0.343, 0.733, 1.924], much * redness))
}

/// The absorption that makes thick hair look `color` (linear).
pub(crate) fn dye(color: V3, rough_around: f32) -> V3 {
    let b = rough_around;
    let k = 5.969 - 0.215 * b + 2.532 * b.powi(2) - 10.73 * b.powi(3) + 5.574 * b.powi(4) + 0.245 * b.powi(5);
    color.map(|c| (c.clamp(1e-3, 0.999).ln() / k).powi(2))
}

impl Fibre {
    /// `along` and `around` are roughnesses from 0 to 1, `tilt` that of the scales in degrees.
    pub fn new(along: f32, around: f32, tilt: f32, ior: f32) -> Fibre {
        let (m, n) = (along.clamp(0.02, 1.0), around.clamp(0.02, 1.0));
        let v = (0.726 * m + 0.812 * m * m + 3.7 * m.powi(20)).powi(2);
        let (s, c) = tilt.to_radians().sin_cos();
        let twice = |(s, c): (f32, f32)| (2.0 * c * s, c * c - s * s);
        let (t2, t4) = (twice((s, c)), twice(twice((s, c))));
        Fibre {
            ior,
            along: [v, 0.25 * v, 4.0 * v, 4.0 * v],
            around: 0.626_657_1 * (0.265 * n + 1.194 * n * n + 5.372 * n.powi(22)),
            tilt: [(s, c), t2, t4],
        }
    }

    /// The hair along the unit `t`, seen from `v` where the ray passes `h` radii (-1..1) to the
    /// side of its middle, counted along `cross(v, t)`.
    pub fn seen(&self, t: V3, v: V3, h: f32, absorb: V3) -> Seen {
        let h = h.clamp(-0.9999, 0.9999);
        let sin_o = dot(v, t).clamp(-0.9999, 0.9999);
        let cos_o = (1.0 - sin_o * sin_o).sqrt();
        let z = norm(sub(v, scale(t, sin_o)));
        let y = cross(z, t);
        let gamma_o = h.asin();
        // Inside, the ray is bent towards the middle.
        let sin_t = sin_o / self.ior;
        let cos_t = (1.0 - sin_t * sin_t).sqrt();
        let eta = (self.ior * self.ior - sin_o * sin_o).sqrt() / cos_o;
        let sin_gt = (h / eta).clamp(-1.0, 1.0);
        let through = absorb.map(|a| (-a * 2.0 * (1.0 - sin_gt * sin_gt).sqrt() / cos_t).exp());
        let f = fresnel(cos_o * (1.0 - h * h).sqrt(), self.ior);
        let tt = through.map(|t| (1.0 - f) * (1.0 - f) * t);
        let trt = [0, 1, 2].map(|k| tt[k] * through[k] * f);
        let rest = [0, 1, 2].map(|k| trt[k] * f * through[k] / (1.0 - through[k] * f));
        let ways = [[f; 3], tt, trt, rest];
        let y_of = |c: V3| (c[0] + c[1] + c[2]).max(0.0);
        let all: f32 = ways.iter().map(|&w| y_of(w)).sum::<f32>().max(1e-9);
        let [(s1, c1), (s2, c2), (s4, c4)] = self.tilt;
        let lean = [
            (sin_o * c2 - cos_o * s2, cos_o * c2 + sin_o * s2),
            (sin_o * c1 + cos_o * s1, cos_o * c1 - sin_o * s1),
            (sin_o * c4 + cos_o * s4, cos_o * c4 - sin_o * s4),
            (sin_o, cos_o),
        ]
        .map(|(s, c)| (s, c.abs()));
        let gamma_t = sin_gt.asin();
        let turn = [0.0, 1.0, 2.0].map(|p: f32| 2.0 * p * gamma_t - 2.0 * gamma_o + p * PI);
        Seen { fibre: *self, t, y, z, ways, chance: ways.map(|w| y_of(w) / all), lean, turn }
    }
}

/// A [`Fibre`] seen from one side.
pub(crate) struct Seen {
    fibre: Fibre,
    t: V3,
    y: V3,
    z: V3,
    /// Share of light that takes each way out, and the chance of following it.
    ways: [V3; WAYS],
    chance: [f32; WAYS],
    /// Per way: sine and cosine of the view's slant, shifted by the scales.
    lean: [(f32, f32); WAYS],
    /// Per way: the angle around the hair that light comes out at.
    turn: [f32; 3],
}

impl Seen {
    /// Light sent on from direction `l`, times its cosine, and the density with which
    /// [`Seen::pick`] picks `l`.
    pub fn send(&self, l: V3) -> (V3, f32) {
        let sin_i = dot(l, self.t).clamp(-1.0, 1.0);
        let cos_i = (1.0 - sin_i * sin_i).sqrt();
        // The view is a quarter turn from `y`.
        let phi = dot(l, self.z).atan2(dot(l, self.y)) - 0.5 * PI;
        let (mut out, mut density) = ([0.0; 3], 0.0);
        for p in 0..WAYS {
            let (sin_o, cos_o) = self.lean[p];
            let m = along(cos_i, cos_o, sin_i, sin_o, self.fibre.along[p]);
            let n = if p < 3 { bump(wrap(phi - self.turn[p]), self.fibre.around) } else { 1.0 / TAU };
            out = add(out, scale(self.ways[p], m * n));
            density += self.chance[p] * m * n;
        }
        (out, density)
    }

    pub fn pick(&self, which: f32, [a, b]: [f32; 2], c: f32) -> V3 {
        let (mut p, mut left) = (0, which);
        while p < WAYS - 1 && left >= self.chance[p] {
            left -= self.chance[p];
            p += 1;
        }
        let ((sin_o, cos_o), v) = (self.lean[p], self.fibre.along[p]);
        let ct = (1.0 + v * (a.max(1e-5) + (1.0 - a) * (-2.0 / v).exp()).ln()).clamp(-1.0, 1.0);
        let st = (1.0 - ct * ct).sqrt();
        let sin_i = (-ct * sin_o + st * (TAU * b).cos() * cos_o).clamp(-1.0, 1.0);
        let cos_i = (1.0 - sin_i * sin_i).sqrt();
        let phi = 0.5 * PI + if p < 3 { self.turn[p] + pick_bump(c, self.fibre.around) } else { TAU * c };
        let (sp, cp) = phi.sin_cos();
        norm(add(scale(self.t, sin_i), add(scale(self.y, cos_i * cp), scale(self.z, cos_i * sp))))
    }
}

/// Unpolarised reflectance going into something denser.
fn fresnel(c: f32, eta: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    let ct = (1.0 - (1.0 - c * c) / (eta * eta)).max(0.0).sqrt();
    let (a, b) = ((eta * c - ct) / (eta * c + ct), (c - eta * ct) / (c + eta * ct));
    0.5 * (a * a + b * b)
}

/// How light spreads along the hair (d'Eon et al. 2011); adds up to 1 over all slants.
fn along(cos_i: f32, cos_o: f32, sin_i: f32, sin_o: f32, v: f32) -> f32 {
    let (a, b) = (cos_i * cos_o / v, sin_i * sin_o / v);
    if v <= 0.1 {
        (ln_i0(a) - b - 1.0 / v + std::f32::consts::LN_2 + (0.5 / v).ln()).exp()
    } else {
        (-b).exp() * i0(a) / ((1.0 / v).sinh() * 2.0 * v)
    }
}

/// The modified Bessel function of the first kind, order 0.
fn i0(x: f32) -> f32 {
    let (mut sum, mut term) = (1.0, 1.0);
    for k in 1..12 {
        term *= x * x / (4.0 * (k * k) as f32);
        sum += term;
    }
    sum
}

fn ln_i0(x: f32) -> f32 {
    if x > 12.0 { x + 0.5 * (-(TAU).ln() + (1.0 / x).ln() + 1.0 / (8.0 * x)) } else { i0(x).ln() }
}

fn wrap(x: f32) -> f32 {
    x - TAU * (x / TAU).round()
}

fn sigmoid(x: f32, s: f32) -> f32 {
    1.0 / (1.0 + (-x / s).exp())
}

/// A logistic hump of width `s` over -pi..pi.
fn bump(x: f32, s: f32) -> f32 {
    let e = (-x.abs() / s).exp();
    e / (s * (1.0 + e) * (1.0 + e)) / (sigmoid(PI, s) - sigmoid(-PI, s))
}

fn pick_bump(u: f32, s: f32) -> f32 {
    let k = sigmoid(PI, s) - sigmoid(-PI, s);
    (-s * (1.0 / (u * k + sigmoid(-PI, s)).clamp(1e-7, 1.0 - 1e-7) - 1.0).ln()).clamp(-PI, PI)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A repeatable, evenly spread value in 0..1.
    fn r(i: u32, k: u32) -> f32 {
        // Steps of an irrational length (the generalised golden ratio) fill the box evenly.
        let step = [0.856_674_88f64, 0.733_891_86, 0.628_706_72, 0.538_597_3][k as usize];
        (0.5 + f64::from(i + 1) * step).fract() as f32
    }

    #[test]
    fn hair_without_pigment_sends_on_all_light_whichever_way_it_is_added_up() {
        for (m, n) in [(0.2, 0.3), (0.3, 0.3), (0.6, 0.9), (1.0, 1.0)] {
            let fibre = Fibre::new(m, n, 2.0, 1.55);
            for v in [[0.0, 0.0, 1.0], [0.6, 0.0, 0.8], [-0.8, 0.36, 0.48]] {
                for h in [-0.9, -0.2, 0.5] {
                    let seen = fibre.seen([1.0, 0.0, 0.0], norm(v), h, [0.0; 3]);
                    let count = 1 << 17;
                    let (mut even, mut own, mut chance) = (0.0f64, 0.0f64, 0.0f64);
                    for i in 0..count {
                        let z = 1.0 - 2.0 * r(i, 0);
                        let (s, c) = (TAU * r(i, 1)).sin_cos();
                        let q = (1.0 - z * z).sqrt();
                        let (f, p) = seen.send([z, q * c, q * s]);
                        even += f64::from(f[0]) * f64::from(4.0 * PI);
                        chance += f64::from(p) * f64::from(4.0 * PI);
                        let (f, p) = seen.send(seen.pick(r(i, 0), [r(i, 1), r(i, 2)], r(i, 3)));
                        own += f64::from(f[1] / p);
                    }
                    let [even, own, chance] = [even, own, chance].map(|x| x / f64::from(count));
                    assert!((even - 1.0).abs() < 0.03 && (own - 1.0).abs() < 0.01 && (chance - 1.0).abs() < 0.03, "{m} {n} {v:?} {h}: {even} {own} {chance}");
                }
            }
        }
    }

    #[test]
    fn dark_hair_takes_light_away_and_red_hair_keeps_the_red() {
        let fibre = Fibre::new(0.3, 0.3, 2.0, 1.55);
        let sum = |absorb: V3| {
            let seen = fibre.seen([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], 0.3, absorb);
            seen.ways.iter().fold([0.0; 3], |a, &w| add(a, w))
        };
        let (blond, black, red) = (sum(pigment(0.25, 0.3)), sum(pigment(0.97, 0.1)), sum(pigment(0.6, 1.0)));
        assert!(blond[0] > 0.7 && black[0] < 0.15, "{blond:?} {black:?}");
        assert!(red[0] > 1.8 * red[2], "{red:?}");
    }
}
