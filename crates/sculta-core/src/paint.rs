//! Surface paint: project a 2D shape (dot, oval, ring, stroke, arc, polygon) along a direction onto
//! a mesh and move the covered surface to its own material. Faces the outline crosses are split
//! along it, so the edge is clean rather than stepped per face, and the mesh stays watertight.
//!
//! The shape lives in a plane through `at` facing `dir` (the direction you look along to see it).
//! Its `u` axis is `dir x up` (screen right) and `v` is screen up. Only the first surface along
//! `dir` through `at` is painted: faces turned away, and surface further than the shape's own size
//! in front of or behind that hit, are left alone.

use crate::math::Vec3;
use crate::mesh::{Material, PolyMesh, Tag};
use smallvec::SmallVec;
use std::collections::HashMap;

/// A 2D shape in the paint plane, in model units.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape2d {
    Circle { r: f64 },
    Ellipse { rx: f64, ry: f64 },
    /// An outline of an ellipse with radii `rx`, `ry` (to the line's centre) and line width `w`.
    Ring { rx: f64, ry: f64, w: f64 },
    /// A round-capped line through `pts` with width `w`.
    Stroke { pts: Vec<[f64; 2]>, w: f64 },
    Polygon { pts: Vec<[f64; 2]> },
}

fn seg_dist(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (abx, aby) = (b[0] - a[0], b[1] - a[1]);
    let (apx, apy) = (p[0] - a[0], p[1] - a[1]);
    let len2 = abx * abx + aby * aby;
    let t = if len2 > 0.0 { ((apx * abx + apy * aby) / len2).clamp(0.0, 1.0) } else { 0.0 };
    let (dx, dy) = (apx - abx * t, apy - aby * t);
    (dx * dx + dy * dy).sqrt()
}

impl Shape2d {
    /// Negative inside. Exact distance for circles, strokes and polygons; ellipses have the exact
    /// zero set, which is all the split needs.
    pub fn sdf(&self, p: [f64; 2]) -> f64 {
        match self {
            Shape2d::Circle { r } => (p[0] * p[0] + p[1] * p[1]).sqrt() - r,
            Shape2d::Ellipse { rx, ry } => {
                let q = ((p[0] / rx).powi(2) + (p[1] / ry).powi(2)).sqrt();
                (q - 1.0) * rx.min(*ry)
            }
            Shape2d::Ring { rx, ry, w } => {
                let q = ((p[0] / rx).powi(2) + (p[1] / ry).powi(2)).sqrt();
                ((q - 1.0) * rx.min(*ry)).abs() - w * 0.5
            }
            Shape2d::Stroke { pts, w } => {
                let d = if pts.len() == 1 {
                    seg_dist(p, pts[0], pts[0])
                } else {
                    pts.windows(2).map(|s| seg_dist(p, s[0], s[1])).fold(f64::INFINITY, f64::min)
                };
                d - w * 0.5
            }
            Shape2d::Polygon { pts } => {
                let n = pts.len();
                let mut d = f64::INFINITY;
                let mut inside = false;
                for i in 0..n {
                    let (a, b) = (pts[i], pts[(i + 1) % n]);
                    d = d.min(seg_dist(p, a, b));
                    if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) {
                        inside = !inside;
                    }
                }
                if inside {
                    -d
                } else {
                    d
                }
            }
        }
    }

    /// Half the larger side of the shape's bounding box.
    pub fn extent(&self) -> f64 {
        let pts_extent = |pts: &[[f64; 2]]| pts.iter().map(|q| q[0].abs().max(q[1].abs())).fold(0.0, f64::max);
        match self {
            Shape2d::Circle { r } => *r,
            Shape2d::Ellipse { rx, ry } => rx.max(*ry),
            Shape2d::Ring { rx, ry, w } => rx.max(*ry) + w * 0.5,
            Shape2d::Stroke { pts, w } => pts_extent(pts) + w * 0.5,
            Shape2d::Polygon { pts } => pts_extent(pts),
        }
    }

    /// Size of the shape's thinnest part (line width, dot radius).
    pub fn feature(&self) -> f64 {
        match self {
            Shape2d::Circle { r } => *r,
            Shape2d::Ellipse { rx, ry } => rx.min(*ry),
            Shape2d::Ring { w, .. } | Shape2d::Stroke { w, .. } => *w,
            Shape2d::Polygon { .. } => self.extent() * 0.3,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        let pos = |v: f64| v.is_finite() && v > 0.0;
        let ok = match self {
            Shape2d::Circle { r } => pos(*r),
            Shape2d::Ellipse { rx, ry } => pos(*rx) && pos(*ry),
            Shape2d::Ring { rx, ry, w } => pos(*rx) && pos(*ry) && pos(*w),
            Shape2d::Stroke { pts, w } => !pts.is_empty() && pos(*w),
            Shape2d::Polygon { pts } => pts.len() >= 3,
        };
        let pts_ok = match self {
            Shape2d::Stroke { pts, .. } | Shape2d::Polygon { pts } => pts.iter().flatten().all(|v| v.is_finite()),
            _ => true,
        };
        if ok && pts_ok {
            Ok(())
        } else {
            Err("paint: the shape needs a positive size (and points for stroke/polygon: 1+ / 3+)".into())
        }
    }
}

/// A parabolic arc of chord `w` whose middle sits `sag` below its ends (a smile; negative `sag`
/// is a frown or a raised brow), as stroke points.
pub fn arc_points(w: f64, sag: f64, segs: usize) -> Vec<[f64; 2]> {
    let segs = segs.max(2);
    (0..=segs)
        .map(|i| {
            let t = i as f64 / segs as f64 * 2.0 - 1.0;
            [t * w * 0.5, sag * (t * t - 1.0)]
        })
        .collect()
}

/// A face corner: vertex, and its UV and colour when the face has them.
type Corner = (usize, Option<[f32; 2]>, Option<[f32; 4]>);

/// One paint stroke.
#[derive(Clone, Debug)]
pub struct PaintSpec {
    pub shape: Shape2d,
    pub at: Vec3,
    pub dir: Vec3,
    pub up: Vec3,
    /// In-plane rotation, degrees counter-clockwise as seen along `dir`.
    pub rot_deg: f64,
    /// Push the painted area in along its normals by this much (negative raises it).
    pub depth: f64,
    pub material: Material,
}

/// Frame of the paint plane: (u, v, dir), all unit.
fn frame(dir: Vec3, mut up: Vec3, rot_deg: f64) -> Result<(Vec3, Vec3, Vec3), String> {
    if ![dir.x, dir.y, dir.z].iter().all(|v| v.is_finite()) || dir.len_sq() <= 1e-18 {
        return Err("paint: dir must be a non-zero direction".into());
    }
    let dir = dir.normalized();
    if up.cross(dir).len_sq() < 1e-8 {
        up = if dir.z.abs() > 0.9 { Vec3::Y } else { Vec3::Z };
    }
    let u0 = dir.cross(up).normalized();
    let v0 = u0.cross(dir).normalized();
    let (s, c) = rot_deg.to_radians().sin_cos();
    Ok((u0 * c + v0 * s, v0 * c - u0 * s, dir))
}

/// Nearest front-facing hit of the ray `o + t * d` (t > 0) with the mesh.
fn first_hit(mesh: &PolyMesh, o: Vec3, d: Vec3) -> Option<f64> {
    let mut best: Option<f64> = None;
    for fi in 0..mesh.faces.len() {
        for [a, b, c] in mesh.triangulate_face(fi) {
            let (p0, p1, p2) = (mesh.verts[a], mesh.verts[b], mesh.verts[c]);
            let e1 = p1 - p0;
            let e2 = p2 - p0;
            if e1.cross(e2).dot(d) >= 0.0 {
                continue;
            }
            let pv = d.cross(e2);
            let det = e1.dot(pv);
            if det.abs() < 1e-18 {
                continue;
            }
            let inv = 1.0 / det;
            let tv = o - p0;
            let u = tv.dot(pv) * inv;
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let qv = tv.cross(e1);
            let v = d.dot(qv) * inv;
            if v < 0.0 || u + v > 1.0 {
                continue;
            }
            let t = e2.dot(qv) * inv;
            if t > 0.0 && best.is_none_or(|b| t < b) {
                best = Some(t);
            }
        }
    }
    best
}

/// Where the line through `at` along `dir` first meets the front of the mesh.
fn surface_point(mesh: &PolyMesh, at: Vec3, dir: Vec3) -> Result<Vec3, String> {
    let diag = mesh.aabb().size().len().max(1e-6);
    let origin = at - dir * (2.0 * diag + (at - mesh.aabb().center()).len());
    let t = first_hit(mesh, origin, dir).ok_or_else(|| {
        format!(
            "paint: nothing to paint: the line through at=({:.3}, {:.3}, {:.3}) along dir misses the mesh's front",
            at.x, at.y, at.z
        )
    })?;
    Ok(origin + dir * t)
}

/// The same point with the directions right, up and out from the surface, for who looks along `dir`.
pub(crate) fn surface_frame(mesh: &PolyMesh, at: Vec3, dir: Vec3, up: Vec3, rot_deg: f64) -> Result<(Vec3, [Vec3; 3]), String> {
    if ![at.x, at.y, at.z, up.x, up.y, up.z, rot_deg].iter().all(|v| v.is_finite()) || mesh.faces.is_empty() {
        return Err("at, up and rot must be finite, and the part not empty".into());
    }
    let (right, up, dir) = frame(dir, up, rot_deg)?;
    Ok((surface_point(mesh, at, dir)?, [right, up, -dir]))
}

fn vertex_normals(mesh: &PolyMesh) -> Vec<Vec3> {
    let mut n = vec![Vec3::ZERO; mesh.verts.len()];
    for fi in 0..mesh.faces.len() {
        let fnrm = mesh.face_normal(fi) * mesh.face_area(fi);
        for &v in &mesh.faces[fi].verts {
            n[v] += fnrm;
        }
    }
    n.into_iter().map(|v| if v.len_sq() > 0.0 { v.normalized() } else { v }).collect()
}

/// Paint `spec` onto `mesh`. Returns the painted mesh and how many faces now carry the paint.
pub fn paint(mesh: &PolyMesh, spec: &PaintSpec, op_id: u32) -> Result<(PolyMesh, usize), String> {
    spec.shape.validate()?;
    if ![spec.at.x, spec.at.y, spec.at.z, spec.rot_deg, spec.depth].iter().all(|v| v.is_finite()) {
        return Err("paint: at, rot and depth must be finite".into());
    }
    if mesh.faces.is_empty() {
        return Err("paint: empty mesh".into());
    }
    let (u_ax, v_ax, dir) = frame(spec.dir, spec.up, spec.rot_deg)?;
    let diag = mesh.aabb().size().len().max(1e-6);
    let hit = surface_point(mesh, spec.at, dir)?;
    let extent = spec.shape.extent();
    let window = extent.max(diag * 0.01);
    const OUT: f64 = 1e30;
    let eps = extent * 1e-6;
    let value = |p: Vec3, n: Vec3| -> f64 {
        let rel = p - hit;
        if n.dot(dir) > -0.15 || rel.dot(dir).abs() > window {
            return OUT;
        }
        let s = spec.shape.sdf([(p - spec.at).dot(u_ax), (p - spec.at).dot(v_ax)]);
        // Keep vertices off the outline so every split is a proper one.
        if s.abs() < eps {
            eps
        } else {
            s
        }
    };
    // Subdivide faces along the outline until they are small next to the shape's thinnest part,
    // so a thin stroke or a small dot cannot slip between vertices.
    let target = spec.shape.feature() * 0.6;
    let mut refined = mesh.clone();
    for _ in 0..5 {
        let normals = vertex_normals(&refined);
        let sv: Vec<f64> = refined.verts.iter().zip(&normals).map(|(&p, &n)| value(p, n)).collect();
        let pick = |verts: &[usize], m: &PolyMesh| -> bool {
            if verts.iter().all(|&v| sv[v] >= OUT * 0.5) {
                return false;
            }
            let n = verts.len();
            let longest = (0..n).map(|i| (m.verts[verts[i]] - m.verts[verts[(i + 1) % n]]).len()).fold(0.0, f64::max);
            longest > target && verts.iter().any(|&v| sv[v].abs() < longest * 1.5)
        };
        if !subdivide_selected(&mut refined, pick) {
            break;
        }
    }
    let mesh = &refined;
    let normals = vertex_normals(mesh);
    let s: Vec<f64> = mesh.verts.iter().zip(&normals).map(|(&p, &n)| value(p, n)).collect();

    let mut out = mesh.clone();
    if out.materials.is_empty() {
        out.materials.push(Material::default());
    }
    let slot = match out.materials.iter().position(|m| m.name == spec.material.name) {
        Some(i) => i as u16,
        None => {
            out.materials.push(spec.material.clone());
            (out.materials.len() - 1) as u16
        }
    };
    let paint_tag: Tag = Tag::from("paint");
    let mut faces = Vec::with_capacity(out.faces.len());
    let mut edge_vert: HashMap<(usize, usize), usize> = HashMap::new();
    let mut painted = 0usize;
    let old_faces = std::mem::take(&mut out.faces);
    for (fi, face) in old_faces.into_iter().enumerate() {
        let ins = face.verts.iter().filter(|&&v| s[v] <= 0.0).count();
        if ins == 0 {
            faces.push(face);
            continue;
        }
        if ins == face.verts.len() {
            let mut f = face;
            f.mat_id = slot;
            f.add_tag(&paint_tag);
            faces.push(f);
            painted += 1;
            continue;
        }
        // Split each triangle of the face along the outline.
        for tri in mesh.triangulate_face_corners(fi) {
            let mut inside: SmallVec<[Corner; 4]> = SmallVec::new();
            let mut outside: SmallVec<[Corner; 4]> = SmallVec::new();
            let corner = |c: usize| (face.verts[c], face.uvs.get(c).copied(), face.colors.get(c).copied());
            for k in 0..3 {
                let (ca, cb) = (tri[k], tri[(k + 1) % 3]);
                let a = corner(ca);
                let b = corner(cb);
                if s[a.0] <= 0.0 {
                    inside.push(a);
                } else {
                    outside.push(a);
                }
                if (s[a.0] <= 0.0) == (s[b.0] <= 0.0) {
                    continue;
                }
                // Crossing on edge a-b, computed from the lower vertex index so both faces agree.
                let (lo, hi) = if a.0 < b.0 { (a.0, b.0) } else { (b.0, a.0) };
                let t_lo = crossing(&s, lo, hi, &out.verts, &normals, &value);
                let vi = *edge_vert.entry((lo, hi)).or_insert_with(|| {
                    let p = out.verts[lo] + (out.verts[hi] - out.verts[lo]) * t_lo;
                    out.verts.push(p);
                    out.verts.len() - 1
                });
                let t = if a.0 == lo { t_lo } else { 1.0 - t_lo };
                let uv = match (a.1, b.1) {
                    (Some(x), Some(y)) => Some([lerp32(x[0], y[0], t), lerp32(x[1], y[1], t)]),
                    _ => None,
                };
                let col = match (a.2, b.2) {
                    (Some(x), Some(y)) => Some(std::array::from_fn(|i| lerp32(x[i], y[i], t))),
                    _ => None,
                };
                inside.push((vi, uv, col));
                outside.push((vi, uv, col));
            }
            for (poly, is_in) in [(inside, true), (outside, false)] {
                if poly.len() < 3 {
                    continue;
                }
                let mut f = face.clone();
                f.verts = poly.iter().map(|c| c.0).collect();
                f.uvs = if poly.iter().all(|c| c.1.is_some()) { poly.iter().filter_map(|c| c.1).collect() } else { Vec::new() };
                f.colors = if poly.iter().all(|c| c.2.is_some()) { poly.iter().filter_map(|c| c.2).collect() } else { Vec::new() };
                f.surface = None;
                f.lineage = out.alloc_lineage();
                f.op_id = op_id;
                if is_in {
                    f.mat_id = slot;
                    f.add_tag(&paint_tag);
                    painted += 1;
                }
                faces.push(f);
            }
        }
    }
    out.faces = faces;
    if spec.depth != 0.0 {
        for (i, &si) in s.iter().enumerate() {
            if si < 0.0 {
                out.verts[i] = out.verts[i] - normals[i] * spec.depth;
            }
        }
    }
    Ok((out, painted))
}

/// Split every edge of the faces `pick` chooses at its midpoint (red-green style: neighbours that
/// share a split edge are cut too, so no T-junction appears). Returns whether anything changed.
fn subdivide_selected(mesh: &mut PolyMesh, pick: impl Fn(&[usize], &PolyMesh) -> bool) -> bool {
    use std::collections::HashSet;
    let key = |a: usize, b: usize| if a < b { (a, b) } else { (b, a) };
    let mut marked: HashSet<(usize, usize)> = HashSet::new();
    for f in &mesh.faces {
        if pick(&f.verts, mesh) {
            let n = f.verts.len();
            for i in 0..n {
                marked.insert(key(f.verts[i], f.verts[(i + 1) % n]));
            }
        }
    }
    if marked.is_empty() {
        return false;
    }
    let mut mid: HashMap<(usize, usize), usize> = HashMap::new();
    let old = std::mem::take(&mut mesh.faces);
    let mut faces = Vec::with_capacity(old.len() * 2);
    for face in &old {
        let n = face.verts.len();
        if !(0..n).any(|i| marked.contains(&key(face.verts[i], face.verts[(i + 1) % n]))) {
            faces.push(face.clone());
            continue;
        }
        let corner = |c: usize| -> Corner { (face.verts[c], face.uvs.get(c).copied(), face.colors.get(c).copied()) };
        let tris: SmallVec<[[usize; 3]; 4]> = if n == 4 {
            // Cut a quad along its shorter diagonal.
            let p = |i: usize| mesh.verts[face.verts[i]];
            if (p(0) - p(2)).len_sq() <= (p(1) - p(3)).len_sq() {
                smallvec::smallvec![[0, 1, 2], [0, 2, 3]]
            } else {
                smallvec::smallvec![[1, 2, 3], [1, 3, 0]]
            }
        } else {
            (1..n - 1).map(|k| [0, k, k + 1]).collect()
        };
        for t in tris {
            let c = [corner(t[0]), corner(t[1]), corner(t[2])];
            let mut m: [Option<Corner>; 3] = [None, None, None];
            for i in 0..3 {
                let (a, b) = (&c[i], &c[(i + 1) % 3]);
                if !marked.contains(&key(a.0, b.0)) {
                    continue;
                }
                let k = key(a.0, b.0);
                let vi = *mid.entry(k).or_insert_with(|| {
                    let p = (mesh.verts[k.0] + mesh.verts[k.1]) * 0.5;
                    mesh.verts.push(p);
                    mesh.verts.len() - 1
                });
                let uv = match (a.1, b.1) {
                    (Some(x), Some(y)) => Some([(x[0] + y[0]) * 0.5, (x[1] + y[1]) * 0.5]),
                    _ => None,
                };
                let col = match (a.2, b.2) {
                    (Some(x), Some(y)) => Some(std::array::from_fn(|j| (x[j] + y[j]) * 0.5)),
                    _ => None,
                };
                m[i] = Some((vi, uv, col));
            }
            let count = m.iter().filter(|x| x.is_some()).count();
            let mut pieces: SmallVec<[[Corner; 3]; 4]> = SmallVec::new();
            match count {
                0 => pieces.push(c),
                3 => {
                    let [m0, m1, m2] = [m[0].expect("3 split"), m[1].expect("3 split"), m[2].expect("3 split")];
                    pieces.push([c[0], m0, m2]);
                    pieces.push([m0, c[1], m1]);
                    pieces.push([m2, m1, c[2]]);
                    pieces.push([m0, m1, m2]);
                }
                _ => {
                    // Rotate so edge 0 (c0-c1) is split; then edge 1 may be split too.
                    let r = (0..3).find(|&i| m[i].is_some() && (count == 1 || m[(i + 1) % 3].is_some())).unwrap_or(0);
                    let cc = [c[r], c[(r + 1) % 3], c[(r + 2) % 3]];
                    let m0 = m[r].expect("rotated to a split edge");
                    match m[(r + 1) % 3] {
                        None => {
                            pieces.push([cc[0], m0, cc[2]]);
                            pieces.push([m0, cc[1], cc[2]]);
                        }
                        Some(m1) => {
                            pieces.push([m0, cc[1], m1]);
                            pieces.push([cc[0], m0, m1]);
                            pieces.push([cc[0], m1, cc[2]]);
                        }
                    }
                }
            }
            for p in pieces {
                let mut f = face.clone();
                f.verts = p.iter().map(|x| x.0).collect();
                f.uvs = if p.iter().all(|x| x.1.is_some()) { p.iter().filter_map(|x| x.1).collect() } else { Vec::new() };
                f.colors = if p.iter().all(|x| x.2.is_some()) { p.iter().filter_map(|x| x.2).collect() } else { Vec::new() };
                f.surface = None;
                f.lineage = mesh.alloc_lineage();
                faces.push(f);
            }
        }
    }
    mesh.faces = faces;
    true
}

fn lerp32(a: f32, b: f32, t: f64) -> f32 {
    a + (b - a) * t as f32
}

/// Where along `lo -> hi` the outline crosses, by bisection on the true shape distance, kept away
/// from the ends so no sliver faces appear.
fn crossing(
    s: &[f64],
    lo: usize,
    hi: usize,
    verts: &[Vec3],
    normals: &[Vec3],
    value: &impl Fn(Vec3, Vec3) -> f64,
) -> f64 {
    let (pa, pb) = (verts[lo], verts[hi]);
    let (sa, sb) = (s[lo], s[hi]);
    let t = if sa.abs() >= 1e29 || sb.abs() >= 1e29 {
        0.5
    } else {
        let n = (normals[lo] + normals[hi]).normalized();
        let (mut a, mut b) = (0.0f64, 1.0f64);
        let a_in = sa <= 0.0;
        for _ in 0..30 {
            let m = 0.5 * (a + b);
            let v = value(pa + (pb - pa) * m, n);
            if (v <= 0.0) == a_in {
                a = m;
            } else {
                b = m;
            }
        }
        0.5 * (a + b)
    };
    t.clamp(0.02, 0.98)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invariants::MeshInvariants;
    use crate::primitives::make_sphere;

    fn spec(shape: Shape2d) -> PaintSpec {
        PaintSpec {
            shape,
            at: Vec3::new(0.0, -1.0, 0.0),
            dir: Vec3::Y,
            up: Vec3::Z,
            rot_deg: 0.0,
            depth: 0.0,
            material: Material { name: "eye".into(), color: [0.1, 0.1, 0.1, 1.0], ..Material::default() },
        }
    }

    fn painted_area(m: &PolyMesh, slot: u16) -> f64 {
        (0..m.faces.len()).filter(|&f| m.faces[f].mat_id == slot).map(|f| m.face_area(f)).sum()
    }

    fn closed(m: &PolyMesh) {
        let inv = MeshInvariants::compute(m);
        assert!(inv.watertight && inv.non_manifold_edges == 0 && inv.boundary_edges == 0, "{inv:?}");
    }

    #[test]
    fn shape_distances() {
        assert!((Shape2d::Circle { r: 1.0 }.sdf([2.0, 0.0]) - 1.0).abs() < 1e-12);
        assert!(Shape2d::Ellipse { rx: 2.0, ry: 1.0 }.sdf([1.9, 0.0]) < 0.0);
        assert!(Shape2d::Ellipse { rx: 2.0, ry: 1.0 }.sdf([0.0, 1.1]) > 0.0);
        let ring = Shape2d::Ring { rx: 1.0, ry: 1.0, w: 0.2 };
        assert!(ring.sdf([1.0, 0.0]) < 0.0 && ring.sdf([0.0, 0.0]) > 0.0);
        let sq = Shape2d::Polygon { pts: vec![[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]] };
        assert!((sq.sdf([0.0, 0.0]) + 1.0).abs() < 1e-12 && sq.sdf([2.0, 0.0]) > 0.0);
        let st = Shape2d::Stroke { pts: arc_points(2.0, 0.5, 8), w: 0.1 };
        assert!(st.sdf([0.0, -0.5]) < 0.0, "a smile dips in the middle");
        assert!(st.sdf([1.0, 0.0]) < 0.0, "and its ends sit at v = 0");
    }

    #[test]
    fn dot_on_a_sphere_splits_cleanly_and_stays_closed() {
        let ball = make_sphere(0.5, 48, 24, 1);
        let (m, n) = paint(&ball, &spec(Shape2d::Circle { r: 0.1 }), 9).expect("paint");
        assert!(n > 0);
        closed(&m);
        assert_eq!(m.materials.len(), 2);
        let area = painted_area(&m, 1);
        let disc = std::f64::consts::PI * 0.1 * 0.1;
        assert!((area - disc).abs() / disc < 0.08, "painted {area} vs projected disc {disc}");
        // Only the front: every painted face looks toward -Y.
        for f in 0..m.faces.len() {
            if m.faces[f].mat_id == 1 {
                assert!(m.face_centroid(f).y < -0.4);
                assert!(m.faces[f].has_tag("paint"));
            }
        }
    }

    #[test]
    fn ring_and_depth_and_material_reuse() {
        let ball = make_sphere(0.5, 48, 24, 1);
        let mut sp = spec(Shape2d::Ring { rx: 0.15, ry: 0.1, w: 0.03 });
        sp.depth = 0.005;
        let (m, _) = paint(&ball, &sp, 9).expect("ring");
        closed(&m);
        sp.shape = Shape2d::Circle { r: 0.03 };
        sp.at = Vec3::new(0.2, -1.0, 0.1);
        let (m2, _) = paint(&m, &sp, 10).expect("second stroke");
        assert_eq!(m2.materials.len(), 2, "same material name reuses its slot");
        closed(&m2);
    }

    #[test]
    fn thin_stroke_on_coarse_faces_is_refined_not_lost() {
        let ball = make_sphere(0.5, 12, 6, 1);
        let mut sp = spec(Shape2d::Stroke { pts: vec![[-0.2, 0.05], [0.2, 0.05]], w: 0.02 });
        sp.at = Vec3::new(0.0, -1.0, 0.0);
        let (m, n) = paint(&ball, &sp, 3).expect("stroke");
        assert!(n > 0, "the stroke must survive coarse faces");
        closed(&m);
        let area = painted_area(&m, 1);
        assert!(area > 0.4 * 0.02 * 0.7, "stroke area {area}");
    }

    #[test]
    fn missing_the_mesh_is_an_error() {
        let ball = make_sphere(0.5, 16, 8, 1);
        let mut sp = spec(Shape2d::Circle { r: 0.1 });
        sp.at = Vec3::new(3.0, 0.0, 0.0);
        assert!(paint(&ball, &sp, 1).is_err());
    }
}
