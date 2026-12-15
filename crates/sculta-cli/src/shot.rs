//! `sculta shot`: render every frame of an animated shot in one process.
use std::path::Path;
use std::time::Instant;

pub fn run(args: &[String]) -> Result<(), String> {
    let mut shot_path = None;
    let mut out = None;
    let mut range = None;
    let mut threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let mut i = 0;
    while i < args.len() {
        let value = |i: usize| args.get(i + 1).cloned().ok_or_else(|| format!("{} needs a value", args[i]));
        match args[i].as_str() {
            "--out" | "-o" => {
                out = Some(value(i)?);
                i += 1;
            }
            "--frames" => {
                range = Some(value(i)?);
                i += 1;
            }
            "--threads" => {
                threads = value(i)?.parse().map_err(|_| "--threads takes a number")?;
                i += 1;
            }
            a if a.starts_with('-') => return Err(format!("unknown option {a}")),
            a => shot_path = Some(a.to_string()),
        }
        i += 1;
    }
    let shot_path = shot_path.ok_or("usage: sculta shot SHOT.json -o f_%04d.png [--frames A..B] [--threads N]")?;
    let out = out.ok_or("--out PATTERN is required, e.g. -o frames/f_%04d.png")?;
    let t0 = Instant::now();
    let (shot, root) = sculta_cine::read_shot(Path::new(&shot_path))?;
    let frames: Vec<i32> = match range.as_deref() {
        None => (shot.frames[0]..=shot.frames[1]).collect(),
        Some(r) => parse_frames(r)?,
    };
    let scene = sculta_cine::load_scene(&shot, &root)?;
    let load = t0.elapsed().as_secs_f64();
    if let Some(dir) = Path::new(&out).parent() {
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
        }
    }
    let secs = sculta_cine::render_frames(&shot, &scene, &frames, &out, threads)?;
    let tris: usize = scene.parts.iter().map(|p| p.tri_mat.len()).sum();
    println!(
        "OK frames={} parts={} tris={} load={:.2}s render={:.2}s ({:.1} ms/frame wall, {} threads)",
        frames.len(),
        scene.parts.len(),
        tris,
        load,
        secs,
        1000.0 * secs / frames.len().max(1) as f64,
        threads
    );
    Ok(())
}

/// `A..B` (inclusive), `N`, or a comma list of either.
fn parse_frames(s: &str) -> Result<Vec<i32>, String> {
    let mut out = Vec::new();
    for item in s.split(',') {
        let bad = || format!("bad --frames item `{item}`");
        if let Some((a, b)) = item.split_once("..") {
            let (a, b): (i32, i32) = (a.trim().parse().map_err(|_| bad())?, b.trim().parse().map_err(|_| bad())?);
            out.extend(a..=b);
        } else {
            out.push(item.trim().parse().map_err(|_| bad())?);
        }
    }
    Ok(out)
}
