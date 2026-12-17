//! Where a frame's time goes, stage by stage (`sculta shot --timings`).

use std::time::{Duration, Instant};

/// The stages a frame is split into, in the order they run.
#[derive(Clone, Copy, Debug)]
pub enum Stage {
    /// Frame set-up: transforms, star culling, sub-frame order.
    Setup,
    Shadows,
    Raster,
    Occlusion,
    Shade,
    Stars,
    Translucent,
    /// Averaging sub-frames, focus blur, bloom and tone mapping.
    Post,
    Png,
}

pub const STAGES: [(Stage, &str); 9] = [
    (Stage::Setup, "setup"),
    (Stage::Shadows, "shadows"),
    (Stage::Raster, "raster"),
    (Stage::Occlusion, "ao"),
    (Stage::Shade, "shade"),
    (Stage::Stars, "stars"),
    (Stage::Translucent, "translucent"),
    (Stage::Post, "post"),
    (Stage::Png, "png"),
];

/// Time per stage, summed over the threads that worked on it, with counts of
/// opaque samples and how many of them were shaded rather than reused.
#[derive(Clone, Debug, Default)]
pub struct Timings {
    pub stage: [Duration; STAGES.len()],
    pub samples: u64,
    pub shaded: u64,
    /// Bytes of shadow map held at once (the largest frame's).
    pub shadow_bytes: usize,
}

impl Timings {
    /// Charge the time since `from` to `s` and restart the clock.
    pub fn lap(&mut self, s: Stage, from: &mut Instant) {
        let now = Instant::now();
        self.stage[s as usize] += now - *from;
        *from = now;
    }

    pub fn merge(&mut self, o: &Timings) {
        for (a, b) in self.stage.iter_mut().zip(&o.stage) {
            *a += *b;
        }
        self.samples += o.samples;
        self.shaded += o.shaded;
        self.shadow_bytes = self.shadow_bytes.max(o.shadow_bytes);
    }

    pub fn total(&self) -> Duration {
        self.stage.iter().sum()
    }

    /// One line: milliseconds per stage, divided by `frames`.
    pub fn line(&self, frames: usize) -> String {
        let per = 1000.0 / frames.max(1) as f64;
        use std::fmt::Write;
        let mut out = format!("total={:.0}", self.total().as_secs_f64() * per);
        for (s, name) in STAGES {
            let _ = write!(out, " {name}={:.0}", self.stage[s as usize].as_secs_f64() * per);
        }
        let pct = 100.0 * self.shaded as f64 / self.samples.max(1) as f64;
        let _ = write!(out, " ms | shaded {pct:.0}% of samples | shadow maps {:.0} MB", self.shadow_bytes as f64 / 1e6);
        out
    }
}
