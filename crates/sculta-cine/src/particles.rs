//! Particles: seeded emitters of soft puffs (smoke, exhaust, dust). Nothing is
//! stepped frame to frame: each puff's place follows from its birth time and
//! age in closed form, so any frame or sub-frame can be drawn on its own.

use crate::math::{self, add, scale, V3};
use crate::shot::{Emitter, Shot};
use crate::sky;

/// One live puff at a moment.
pub struct Puff {
    pub pos: V3,
    pub radius: f32,
    /// Linear colour it scatters, and how strongly it glows by itself.
    pub color: V3,
    pub glow: f32,
    pub alpha: f32,
    /// Seeds its grain.
    pub id: u32,
}

/// Every puff alive at frame time `time`.
pub fn at(shot: &Shot, time: f32) -> Vec<Puff> {
    let mut out = Vec::new();
    let fps = shot.fps.max(1e-3);
    for (ei, e) in shot.particles.iter().enumerate() {
        // Births run at `rate` per frame from frames[0]; those born in the last `life` frames live.
        let first = ((time - e.life - e.frames[0]) * e.rate).floor().max(0.0) as i64;
        let last = ((e.frames[1].min(time) - e.frames[0]) * e.rate).floor() as i64;
        for i in first..=last {
            let born = e.frames[0] + i as f32 / e.rate;
            let age = time - born;
            if age < 0.0 || age >= e.life {
                continue;
            }
            out.push(puff(e, ei as i32, i as i32, born, age, fps, shot));
        }
    }
    out
}

fn puff(e: &Emitter, ei: i32, i: i32, born: f32, age: f32, fps: f32, shot: &Shot) -> Puff {
    let rnd = |k: i32| 2.0 * sky::hash3(i, ei, k, e.seed) - 1.0;
    let jitter = |k: i32| [rnd(k), rnd(k + 1), rnd(k + 2)];
    // Born at the emitter as it was then, moving the way it pointed.
    let (mut start, mut v0) = (e.pos, e.velocity);
    if let Some(g) = &e.group {
        let x = shot.group_xform(g, born);
        (start, v0) = (x.point(e.pos), x.dir(e.velocity));
    }
    start = add(start, scale(jitter(0), e.radius));
    v0 = add(v0, scale(jitter(3), e.spread));
    let s = age / fps;
    // Drag pulls the velocity towards the wind plus the terminal rise from lift.
    let lift = [0.0, 0.0, e.lift];
    let mut pos = if e.drag > 1e-4 {
        let k = e.drag;
        let terminal = add(e.wind, scale(lift, 1.0 / k));
        add(add(start, scale(terminal, s)), scale(math::sub(v0, terminal), (1.0 - (-k * s).exp()) / k))
    } else {
        add(add(start, scale(v0, s)), scale(lift, 0.5 * s * s))
    };
    if e.turbulence > 0.0 {
        // Noise over birth time and age: puffs born together swirl together,
        // so the plume bends as one and breaks up as it ages.
        let b = born / fps;
        let swirl = [0, 1, 2].map(|k| 2.0 * sky::fbm([0.7 * b + 13.0 * k as f32, 0.8 * s, ei as f32 * 3.7], 2, e.seed.wrapping_add(51 + k)) - 1.0);
        pos = add(pos, scale(swirl, e.turbulence * s));
    }
    let u = age / e.life;
    let lerp = |a: f32, b: f32| a + (b - a) * u;
    Puff {
        pos,
        radius: lerp(e.size[0], e.size[1]) * (1.0 + 0.25 * rnd(6)),
        color: math::lerp(e.color[0], e.color[1], u),
        glow: e.glow,
        // A quick fade-in so births do not pop.
        alpha: lerp(e.alpha[0], e.alpha[1]) * math::smoothstep(0.0, 0.04, u),
        id: (i as u32).wrapping_mul(31).wrapping_add(ei as u32),
    }
}
