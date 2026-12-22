//! Voronoi fracture: cut a closed part into watertight chunks for game destruction.
//!
//! Each chunk is the part clipped to one Voronoi cell: the part is bisected by the plane halfway
//! between its seed and every other seed (nearest first), with the exact planar clip and cap of
//! [`crate::remesh::bisect_mesh`]. Outside faces keep their tags, materials, UVs and colours; the
//! faces the cuts make are tagged [`INNER_TAG`] and can get their own material, so a game shows
//! stone, wood grain or rebar inside. Seeds are spread by best-candidate sampling inside the part
//! (concave parts included) and are a pure function of `seed`, so a fracture repeats exactly.
//! Chunks are disjoint and together hold the part's volume.
//!
//! With [`FractureOpts::radial`] the seeds sit on spokes and rings around `focus` in the plane
//! across the part's thinnest axis, so a pane breaks the way glass does: cracks running out from
//! the hit and rings between them, small pieces near the hit and long ones at the edge.

use crate::math::Vec3;
use crate::mesh::{PolyMesh, Tag};

/// Tag on every face a fracture cut makes.
pub const INNER_TAG: &str = "inner";
/// Tag [`crate::remesh::bisect_mesh`] puts on its caps.
const CAP_TAG: &str = "bisect_cap";
/// Most chunks one fracture makes.
pub const MAX_PIECES: usize = 64;

/// How a fracture is shaped.
#[derive(Debug, Clone, Copy)]
pub struct FractureOpts {
    /// Number of seeds (chunks before empty cells are dropped), 2 to [`MAX_PIECES`].
    pub pieces: usize,
    /// Random seed: the same seed gives the same chunks.
    pub seed: u64,
    /// Seeds are packed towards this point (an impact), if given: chunks are small near it.
    pub focus: Option<Vec3>,
    /// Stretch of the cells along `grain` (1 = round chunks; 4 = splinters along the grain).
    pub stretch: f64,
    /// Grain direction for `stretch` (wood fibre, a pipe's axis).
    pub grain: Vec3,
    /// Glass pattern: spokes from `focus` (or the middle) and rings around it, across the part's
    /// thinnest axis. About `pieces` chunks: `rings x spokes` seeds, at least three spokes.
    pub radial: bool,
}

impl Default for FractureOpts {
    fn default() -> Self {
        Self {
            pieces: 8,
            seed: 0,
            focus: None,
            stretch: 1.0,
            grain: Vec3::Z,
            radial: false,
        }
    }
}

/// Splits a closed `mesh` into Voronoi chunks. Returns the non-empty chunks, each a closed mesh
/// whose cut faces carry [`INNER_TAG`] and use material `inner_mat` (an index into the chunk's
/// `materials`, appended by the caller) when given.
pub fn fracture(
    mesh: &PolyMesh,
    opts: &FractureOpts,
    inner_mat: Option<u16>,
    op_id: u32,
) -> Result<Vec<PolyMesh>, String> {
    if !(2..=MAX_PIECES).contains(&opts.pieces) {
        return Err(format!(
            "fracture: pieces must be 2 to {MAX_PIECES} (got {})",
            opts.pieces
        ));
    }
    if mesh.faces.is_empty() {
        return Err("fracture: empty mesh".into());
    }
    let tris = triangles(mesh);
    let seeds = if opts.radial {
        radial_seeds(mesh, opts)
    } else {
        place_seeds(mesh, &tris, opts)?
    };
    // Cells are found in a space squashed along the grain, so `stretch` makes long cells.
    let g = if opts.grain.len_sq() > 1e-12 {
        opts.grain.normalized()
    } else {
        Vec3::Z
    };
    let squash = 1.0 / opts.stretch.max(1.0);
    let warp = |p: Vec3| p - g * (p.dot(g) * (1.0 - squash));
    let ws: Vec<Vec3> = seeds.iter().map(|&s| warp(s)).collect();

    // Earlier cuts by the caller may already carry the cap tag: keep them as outside faces.
    let mut src = mesh.clone();
    for f in &mut src.faces {
        if f.has_tag(CAP_TAG) {
            f.tags.retain(|t| t.as_str() != CAP_TAG);
            f.add_tag("bisect_cap_src");
        }
    }

    let mut out = Vec::new();
    for i in 0..seeds.len() {
        let mut order: Vec<usize> = (0..seeds.len()).filter(|&j| j != i).collect();
        order.sort_by(|&a, &b| {
            (ws[a] - ws[i])
                .len_sq()
                .partial_cmp(&(ws[b] - ws[i]).len_sq())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut piece = src.clone();
        let mut empty = false;
        for j in order {
            // Bisector of the warped seeds, mapped back to model space: warp is linear (W = I -
            // (1-s) g g^T, symmetric), so n_model = W^T n_warp = W n_warp, offset unchanged.
            let nw = ws[j] - ws[i];
            let off = nw.dot((ws[i] + ws[j]) * 0.5);
            let n = warp(nw);
            let nl = n.len();
            if nl < 1e-12 {
                continue;
            }
            let (n, off) = (n * (1.0 / nl), off / nl);
            let eps = 1e-9 * (1.0 + off.abs());
            let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
            for v in &piece.verts {
                let d = n.dot(*v);
                lo = lo.min(d);
                hi = hi.max(d);
            }
            if hi <= off + eps {
                continue; // wholly on this seed's side
            }
            if lo >= off - eps {
                empty = true; // wholly on the other side
                break;
            }
            piece = crate::remesh::bisect_mesh(&piece, n, off, false, op_id)
                .map_err(|e| format!("fracture: cell {i}: {e}"))?;
            if piece.faces.is_empty() {
                empty = true;
                break;
            }
            // Name this cut's cap, so later cuts that split it can be merged back (below).
            let cut = Tag::from(format!("__cut{j}").as_str());
            for f in &mut piece.faces {
                if f.has_tag(CAP_TAG) {
                    f.tags.retain(|t| t.as_str() != CAP_TAG);
                    f.tags.push(cut.clone());
                }
            }
        }
        if !empty {
            merge_cut_faces(&mut piece);
        }
        if empty || piece.faces.is_empty() {
            continue;
        }
        let inner = Tag::from(INNER_TAG);
        for f in &mut piece.faces {
            if f.tags.iter().any(|t| t.as_str().starts_with("__cut")) {
                f.tags.retain(|t| !t.as_str().starts_with("__cut"));
                f.tags.push(inner.clone());
                if let Some(m) = inner_mat {
                    f.mat_id = m;
                }
            }
        }
        out.push(piece);
    }
    if out.is_empty() {
        return Err("fracture: no chunk kept any of the part".into());
    }
    Ok(out)
}

/// Later cuts split earlier caps into triangles. Each cut's faces lie in one plane, so where
/// they form simple patches (one outer loop each, no holes) they are replaced by one polygon per
/// patch, keeping every boundary vertex so the shared edges still match. A cell face of a
/// convex cell is convex, so this is the common case; anything else is left as it was.
fn merge_cut_faces(piece: &mut PolyMesh) {
    use std::collections::HashMap;
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, f) in piece.faces.iter().enumerate() {
        if let Some(t) = f.tags.iter().find(|t| t.as_str().starts_with("__cut")) {
            groups.entry(t.as_str().to_string()).or_default().push(i);
        }
    }
    let mut drop = vec![false; piece.faces.len()];
    let mut add = Vec::new();
    for (_, idx) in groups {
        if idx.len() < 2 {
            continue;
        }
        let mut half: HashMap<(usize, usize), ()> = HashMap::new();
        for &fi in &idx {
            let v = &piece.faces[fi].verts;
            for k in 0..v.len() {
                half.insert((v[k], v[(k + 1) % v.len()]), ());
            }
        }
        let mut next: HashMap<usize, usize> = HashMap::new();
        let mut ok = true;
        for &(a, b) in half.keys() {
            if half.contains_key(&(b, a)) {
                continue;
            }
            if next.insert(a, b).is_some() {
                ok = false; // a vertex where two patches touch: leave it
                break;
            }
        }
        if !ok || next.is_empty() {
            continue;
        }
        // Walk the loops.
        let mut loops: Vec<Vec<usize>> = Vec::new();
        let mut seen: HashMap<usize, ()> = HashMap::new();
        let mut starts: Vec<usize> = next.keys().copied().collect();
        starts.sort_unstable();
        for s in starts {
            if seen.contains_key(&s) {
                continue;
            }
            let mut lp = vec![s];
            seen.insert(s, ());
            let mut cur = next[&s];
            while cur != s {
                if seen.insert(cur, ()).is_some() || lp.len() > next.len() {
                    ok = false;
                    break;
                }
                lp.push(cur);
                match next.get(&cur) {
                    Some(&n) => cur = n,
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            if !ok {
                break;
            }
            loops.push(lp);
        }
        if !ok {
            continue;
        }
        // Holes wind against the patch: compare each loop's area vector with the faces' normal.
        let normal = idx.iter().fold(Vec3::ZERO, |acc, &fi| {
            acc + newell(piece, &piece.faces[fi].verts)
        });
        if loops.iter().any(|lp| newell(piece, lp).dot(normal) <= 0.0) {
            continue;
        }
        let template = piece.faces[idx[0]].clone();
        for &fi in &idx {
            drop[fi] = true;
        }
        for lp in loops {
            let mut f = template.clone();
            f.verts = lp.into_iter().collect();
            f.uvs.clear();
            f.colors.clear();
            add.push(f);
        }
    }
    if add.is_empty() {
        return;
    }
    let mut kept: Vec<_> = std::mem::take(&mut piece.faces)
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !drop[*i])
        .map(|(_, f)| f)
        .collect();
    kept.extend(add);
    piece.faces = kept;
    piece.compact_unused_verts();
}

/// Area vector of a polygon (Newell's method): its direction is the polygon's normal.
fn newell(m: &PolyMesh, v: &[usize]) -> Vec3 {
    let mut n = Vec3::ZERO;
    for k in 0..v.len() {
        let a = m.verts[v[k]];
        let b = m.verts[v[(k + 1) % v.len()]];
        n += Vec3::new(
            (a.y - b.y) * (a.z + b.z),
            (a.z - b.z) * (a.x + b.x),
            (a.x - b.x) * (a.y + b.y),
        );
    }
    n
}

fn triangles(mesh: &PolyMesh) -> Vec<[Vec3; 3]> {
    let mut t = Vec::with_capacity(mesh.faces.len() * 2);
    for f in &mesh.faces {
        for k in 1..f.verts.len().saturating_sub(1) {
            t.push([
                mesh.verts[f.verts[0]],
                mesh.verts[f.verts[k]],
                mesh.verts[f.verts[k + 1]],
            ]);
        }
    }
    t
}

/// Inside test by ray parity along a slightly skewed axis (avoids grazing edges of
/// axis-aligned boxes).
fn inside(p: Vec3, tris: &[[Vec3; 3]]) -> bool {
    let d = Vec3::new(0.5773, 0.5774, 0.5775).normalized();
    let mut hits = 0usize;
    for [a, b, c] in tris {
        let e1 = *b - *a;
        let e2 = *c - *a;
        let h = d.cross(e2);
        let det = e1.dot(h);
        if det.abs() < 1e-14 {
            continue;
        }
        let inv = 1.0 / det;
        let s = p - *a;
        let u = s.dot(h) * inv;
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = s.cross(e1);
        let v = d.dot(q) * inv;
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        if e2.dot(q) * inv > 1e-12 {
            hits += 1;
        }
    }
    hits % 2 == 1
}

/// SplitMix64: small, fast and the same on every platform.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Seeds on spokes and rings around the focus, in the plane through the middle of the part's
/// thinnest axis. Seeds of one ring share a radius, so the bisectors between neighbours are exact
/// spokes through the centre; the first ring's cells all meet there. Rings get wider outwards.
fn radial_seeds(mesh: &PolyMesh, opts: &FractureOpts) -> Vec<Vec3> {
    let bb = mesh.aabb();
    let size = bb.size();
    let mid = (bb.min + bb.max) * 0.5;
    let sz = [size.x, size.y, size.z];
    let thin = (0..3)
        .min_by(|&a, &b| {
            sz[a]
                .partial_cmp(&sz[b])
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or(2);
    let axis = |i: usize| match i {
        0 => Vec3::X,
        1 => Vec3::Y,
        _ => Vec3::Z,
    };
    let (n, u, v) = (axis(thin), axis((thin + 1) % 3), axis((thin + 2) % 3));
    // The centre: the focus, moved to the middle of the thickness.
    let f = opts.focus.unwrap_or(mid);
    let c = f + n * (mid - f).dot(n);
    let mut reach: f64 = 0.0;
    for corner in [
        bb.min,
        bb.max,
        Vec3::new(bb.min.x, bb.max.y, bb.min.z),
        Vec3::new(bb.max.x, bb.min.y, bb.max.z),
        Vec3::new(bb.min.x, bb.min.y, bb.max.z),
        Vec3::new(bb.max.x, bb.max.y, bb.min.z),
        Vec3::new(bb.min.x, bb.max.y, bb.max.z),
        Vec3::new(bb.max.x, bb.min.y, bb.min.z),
    ] {
        let d = corner - c;
        reach = reach.max((d - n * d.dot(n)).len());
    }
    let reach = reach.max(1e-9);
    let rings = ((opts.pieces as f64 / 2.5).sqrt().round() as usize).clamp(1, 8);
    let spokes = (opts.pieces / rings).max(3);
    let mut rng = Rng(opts.seed ^ 0x61A5_5000_0000_0007);
    let base = rng.unit() * std::f64::consts::TAU;
    let step = std::f64::consts::TAU / spokes as f64;
    let angles: Vec<f64> = (0..spokes)
        .map(|i| base + (i as f64 + (rng.unit() - 0.5) * 0.55) * step)
        .collect();
    let mut seeds = Vec::with_capacity(rings * spokes);
    for k in 0..rings {
        let t = (k as f64 + 0.6) / rings as f64;
        let ring = reach * t.powf(1.7) * (0.9 + 0.2 * rng.unit());
        for &a in &angles {
            // The first ring stays round so its cells meet at the centre; later ones wobble.
            let r = if k == 0 {
                ring
            } else {
                ring * (0.93 + 0.14 * rng.unit())
            };
            seeds.push(c + u * (r * a.cos()) + v * (r * a.sin()));
        }
    }
    seeds
}

/// Best-candidate sampling inside the part: each seed is the candidate farthest from the seeds so
/// far (weighted towards `focus` when given), so chunks come out evenly sized.
fn place_seeds(
    mesh: &PolyMesh,
    tris: &[[Vec3; 3]],
    opts: &FractureOpts,
) -> Result<Vec<Vec3>, String> {
    let bb = mesh.aabb();
    let size = bb.size();
    let mut rng = Rng(opts.seed ^ 0xF4AC_7E5E_ED00_0001);
    let pick = |rng: &mut Rng| -> Option<Vec3> {
        for _ in 0..64 {
            let p = Vec3::new(
                bb.min.x + size.x * rng.unit(),
                bb.min.y + size.y * rng.unit(),
                bb.min.z + size.z * rng.unit(),
            );
            if inside(p, tris) {
                return Some(p);
            }
        }
        None
    };
    let diag = size.len().max(1e-9);
    let mut seeds: Vec<Vec3> = Vec::with_capacity(opts.pieces);
    while seeds.len() < opts.pieces {
        let mut best: Option<(f64, Vec3)> = None;
        for _ in 0..12 {
            let Some(p) = pick(&mut rng) else { continue };
            let mut d = seeds
                .iter()
                .map(|s| (*s - p).len())
                .fold(f64::INFINITY, f64::min);
            if let Some(f) = opts.focus {
                // Near the focus, seeds may sit closer together.
                d *= 0.35 + 1.3 * ((p - f).len() / diag).min(1.0);
            }
            if best.is_none_or(|(bd, _)| d > bd) {
                best = Some((d, p));
            }
        }
        match best {
            Some((_, p)) => seeds.push(p),
            None => {
                return Err(
                    "fracture: could not find the inside of the part (is it closed?)".into(),
                )
            }
        }
    }
    Ok(seeds)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(s: f64) -> PolyMesh {
        crate::primitives::make_box(s, s, s, 1)
    }

    #[test]
    fn chunks_are_closed_and_hold_the_volume() {
        let m = cube(2.0);
        let v0 = m.signed_volume();
        let chunks = fracture(
            &m,
            &FractureOpts {
                pieces: 9,
                seed: 3,
                ..Default::default()
            },
            None,
            1,
        )
        .unwrap();
        assert!(chunks.len() >= 6, "{} chunks", chunks.len());
        let mut sum = 0.0;
        for c in &chunks {
            let inv = crate::invariants::MeshInvariants::compute(c);
            assert!(
                inv.watertight && inv.non_manifold_edges == 0,
                "chunk not closed"
            );
            assert!(
                c.faces.iter().any(|f| f.has_tag(INNER_TAG)),
                "chunk has no cut face"
            );
            sum += c.signed_volume();
        }
        assert!((sum - v0).abs() < v0 * 1e-6, "volume {sum} vs {v0}");
        // A cube cell has at most a few dozen faces once each cut is one polygon again.
        let worst = chunks.iter().map(|c| c.faces.len()).max().unwrap();
        assert!(worst < 40, "a chunk has {worst} faces");
    }

    #[test]
    fn same_seed_same_chunks() {
        let m = cube(1.0);
        let o = FractureOpts {
            pieces: 5,
            seed: 42,
            ..Default::default()
        };
        let a = fracture(&m, &o, None, 1).unwrap();
        let b = fracture(&m, &o, None, 1).unwrap();
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x.verts.len(), y.verts.len());
            assert!((x.signed_volume() - y.signed_volume()).abs() < 1e-12);
        }
        let c = fracture(&m, &FractureOpts { seed: 43, ..o }, None, 1).unwrap();
        assert!(a
            .iter()
            .zip(&c)
            .any(|(x, y)| (x.signed_volume() - y.signed_volume()).abs() > 1e-9));
    }

    #[test]
    fn inner_faces_get_the_inner_material() {
        let mut m = cube(1.0);
        m.materials.push(crate::mesh::Material::default());
        let chunks = fracture(
            &m,
            &FractureOpts {
                pieces: 4,
                seed: 1,
                ..Default::default()
            },
            Some(7),
            1,
        )
        .unwrap();
        for c in &chunks {
            for f in &c.faces {
                assert_eq!(f.has_tag(INNER_TAG), f.mat_id == 7);
            }
        }
    }

    #[test]
    fn grain_makes_long_chunks() {
        let m = crate::primitives::make_box(0.3, 0.3, 3.0, 1);
        let o = FractureOpts {
            pieces: 8,
            seed: 5,
            stretch: 6.0,
            grain: Vec3::Z,
            focus: None,
            radial: false,
        };
        let chunks = fracture(&m, &o, None, 1).unwrap();
        let mean_aspect: f64 = chunks
            .iter()
            .map(|c| {
                let s = c.aabb().size();
                s.z / s.x.max(s.y)
            })
            .sum::<f64>()
            / chunks.len() as f64;
        assert!(mean_aspect > 1.5, "aspect {mean_aspect}");
    }

    #[test]
    fn radial_breaks_a_pane_like_glass() {
        let m = crate::primitives::make_box(1.0, 1.2, 0.01, 1);
        let v0 = m.signed_volume();
        let bb = m.aabb();
        let mid = (bb.min + bb.max) * 0.5;
        let hit = mid + Vec3::new(0.2, -0.15, 0.3); // off the pane: moved to its middle
        let o = FractureOpts {
            pieces: 30,
            seed: 9,
            focus: Some(hit),
            radial: true,
            ..Default::default()
        };
        let chunks = fracture(&m, &o, None, 1).unwrap();
        assert!(chunks.len() >= 15, "{} chunks", chunks.len());
        let centre = Vec3::new(hit.x, hit.y, mid.z);
        let mut sum = 0.0;
        let mut meet = 0;
        let (mut near, mut far) = (f64::INFINITY, 0.0f64);
        for c in &chunks {
            let inv = crate::invariants::MeshInvariants::compute(c);
            assert!(
                inv.watertight && inv.non_manifold_edges == 0,
                "chunk not closed"
            );
            // Every piece goes through the glass.
            assert!((c.aabb().size().z - 0.01).abs() < 1e-9);
            let vol = c.signed_volume();
            sum += vol;
            let cb = c.aabb();
            let cc = (cb.min + cb.max) * 0.5;
            let d = ((cc.x - centre.x).powi(2) + (cc.y - centre.y).powi(2)).sqrt();
            if d < 0.12 {
                near = near.min(vol);
            } else if d > 0.4 {
                far = far.max(vol);
            }
            if c.verts
                .iter()
                .any(|p| (p.x - centre.x).hypot(p.y - centre.y) < 1e-6)
            {
                meet += 1;
            }
        }
        assert!((sum - v0).abs() < v0 * 1e-6, "volume {sum} vs {v0}");
        // The cracks start at the hit: the first ring's pieces all meet there.
        assert!(meet >= 3, "{meet} pieces meet at the hit");
        assert!(near < far * 0.3, "near {near} far {far}");
    }

    #[test]
    fn rejects_bad_counts() {
        assert!(fracture(
            &cube(1.0),
            &FractureOpts {
                pieces: 1,
                ..Default::default()
            },
            None,
            1
        )
        .is_err());
        assert!(fracture(
            &cube(1.0),
            &FractureOpts {
                pieces: 65,
                ..Default::default()
            },
            None,
            1
        )
        .is_err());
    }
}
