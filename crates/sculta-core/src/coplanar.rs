//! Same-facing coplanar faces of two differently coloured parts, which flicker (z-fight) in
//! real-time renderers. The shared area is the exact intersection of the two parts' triangles, so
//! concave faces and holes count only where there is surface.

use std::cell::OnceCell;

use crate::math::{Aabb, Vec3};
use crate::mesh::PolyMesh;

/// Faces further apart than this fraction of the pair's joint bbox diagonal are not coplanar.
const PLANE_RATIO: f64 = 1e-4;
/// Smaller shared areas than this fraction of the smaller part's squared bbox diagonal are ignored.
const AREA_RATIO: f64 = 1e-4;
/// Display (sRGB) colour distance below which flicker between two faces is hard to see.
const COLOR_DISTANCE: f64 = 0.15;
/// `1 - cos` of the largest angle between normals that still counts as the same direction.
const NORMAL_SLACK: f64 = 5e-9;

#[derive(Clone, Copy)]
struct Tri {
    p: [Vec3; 3],
    n: Vec3,
    color: [f32; 4],
    bounds: Aabb,
}

/// One part's triangles, built only if a pair needs them.
#[derive(Default)]
pub(crate) struct PartTris(OnceCell<Vec<Tri>>);

/// The largest shared plane of a pair, and the area over all of its shared planes.
pub(crate) struct Shared {
    pub total: f64,
    pub planes: usize,
    pub normal: Vec3,
    pub at: Vec3,
}

fn face_color(mesh: &PolyMesh, mat_id: u16) -> [f32; 4] {
    let last = mesh.materials.len().checked_sub(1);
    last.map_or_else(
        || crate::mesh::Material::default().color,
        |last| mesh.materials[usize::from(mat_id).min(last)].color,
    )
}

fn differ(a: [f32; 4], b: [f32; 4]) -> bool {
    let d2: f64 = (0..3).map(|i| f64::from(a[i] - b[i]).powi(2)).sum();
    d2 >= COLOR_DISTANCE * COLOR_DISTANCE
}

/// Whether any material of `a` is visibly different from any material of `b`.
fn palettes_differ(a: &PolyMesh, b: &PolyMesh) -> bool {
    let n = |m: &PolyMesh| m.materials.len().max(1) as u16;
    (0..n(a)).any(|i| (0..n(b)).any(|j| differ(face_color(a, i), face_color(b, j))))
}

fn triangles(mesh: &PolyMesh) -> Vec<Tri> {
    let mut out = Vec::with_capacity(mesh.faces.len() * 2);
    for (fi, face) in mesh.faces.iter().enumerate() {
        let color = face_color(mesh, face.mat_id);
        for idx in mesh.triangulate_face(fi) {
            let p = idx.map(|i| mesh.verts[i]);
            let cross = (p[1] - p[0]).cross(p[2] - p[0]);
            if cross.len_sq() <= 0.0 {
                continue;
            }
            let mut bounds = Aabb::empty();
            p.iter().for_each(|&v| bounds.include(v));
            out.push(Tri {
                p,
                n: cross.normalized(),
                color,
                bounds,
            });
        }
    }
    out
}

/// Area and centroid of the part of convex polygon `subject` inside counter-clockwise `clip`.
fn clip_area(subject: [[f64; 2]; 3], clip: [[f64; 2]; 3]) -> Option<(f64, [f64; 2])> {
    let mut poly: Vec<[f64; 2]> = subject.to_vec();
    for i in 0..3 {
        let (a, b) = (clip[i], clip[(i + 1) % 3]);
        let side = |p: [f64; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        let mut next = Vec::with_capacity(poly.len() + 1);
        for k in 0..poly.len() {
            let (p, q) = (poly[k], poly[(k + 1) % poly.len()]);
            let (sp, sq) = (side(p), side(q));
            if sp >= 0.0 {
                next.push(p);
            }
            if (sp >= 0.0) != (sq >= 0.0) {
                let t = sp / (sp - sq);
                next.push([p[0] + (q[0] - p[0]) * t, p[1] + (q[1] - p[1]) * t]);
            }
        }
        poly = next;
        if poly.len() < 3 {
            return None;
        }
    }
    let (mut area2, mut cx, mut cy) = (0.0, 0.0, 0.0);
    let o = poly[0];
    for w in poly[1..].windows(2) {
        let a = (w[0][0] - o[0]) * (w[1][1] - o[1]) - (w[0][1] - o[1]) * (w[1][0] - o[0]);
        area2 += a;
        cx += a * (o[0] + w[0][0] + w[1][0]) / 3.0;
        cy += a * (o[1] + w[0][1] + w[1][1]) / 3.0;
    }
    (area2 > 0.0).then_some((0.5 * area2, [cx / area2, cy / area2]))
}

/// Shared same-facing area of two differently coloured parts, or `None` if too small to matter.
/// `budget` counts triangle pairs still allowed; the check stops when it reaches zero.
pub(crate) fn shared_faces(
    a: (&PolyMesh, Aabb, &PartTris),
    b: (&PolyMesh, Aabb, &PartTris),
    budget: &mut usize,
) -> Option<Shared> {
    let ((mesh_a, bb_a, tris_a), (mesh_b, bb_b, tris_b)) = (a, b);
    if !palettes_differ(mesh_a, mesh_b) {
        return None;
    }
    let mut joint = bb_a;
    joint.include(bb_b.min);
    joint.include(bb_b.max);
    let tol = PLANE_RATIO * joint.size().len();
    let smaller = bb_a.size().len().min(bb_b.size().len());
    let min_area = AREA_RATIO * smaller * smaller;
    // Only triangles reaching into both boxes can be shared.
    let lo = bb_a.min.max(bb_b.min) - Vec3::splat(tol);
    let hi = bb_a.max.min(bb_b.max) + Vec3::splat(tol);
    let near = |t: &&Tri| {
        let (min, max) = (t.bounds.min, t.bounds.max);
        min.x <= hi.x
            && max.x >= lo.x
            && min.y <= hi.y
            && max.y >= lo.y
            && min.z <= hi.z
            && max.z >= lo.z
    };
    // Sweep along the longest side of the common box.
    let size = hi - lo;
    let axis = if size.x >= size.y && size.x >= size.z {
        0
    } else if size.y >= size.z {
        1
    } else {
        2
    };
    let key = |v: Vec3| v.to_array()[axis];
    let ta = tris_a.0.get_or_init(|| triangles(mesh_a));
    let mut tb: Vec<&Tri> = tris_b
        .0
        .get_or_init(|| triangles(mesh_b))
        .iter()
        .filter(near)
        .collect();
    tb.sort_unstable_by(|x, y| key(x.bounds.min).total_cmp(&key(y.bounds.min)));
    let widest = tb
        .iter()
        .map(|t| key(t.bounds.max) - key(t.bounds.min))
        .fold(0.0, f64::max);

    // Shared area per plane: (normal, offset, area, area-weighted centroid).
    let mut planes: Vec<(Vec3, f64, f64, Vec3)> = Vec::new();
    for s in ta.iter().filter(near) {
        let start = tb.partition_point(|t| key(t.bounds.min) < key(s.bounds.min) - widest - tol);
        let u = (s.p[1] - s.p[0]).normalized();
        let v = s.n.cross(u);
        let flat = |p: Vec3| [(p - s.p[0]).dot(u), (p - s.p[0]).dot(v)];
        for t in &tb[start..] {
            if key(t.bounds.min) > key(s.bounds.max) + tol || *budget == 0 {
                break;
            }
            *budget -= 1;
            if !s.bounds.overlaps(&t.bounds, tol)
                || s.n.dot(t.n) < 1.0 - NORMAL_SLACK
                || !differ(s.color, t.color)
                || t.p.iter().any(|&p| (p - s.p[0]).dot(s.n).abs() > tol)
            {
                continue;
            }
            let Some((area, c)) = clip_area(s.p.map(flat), t.p.map(flat)) else {
                continue;
            };
            let at = s.p[0] + u * c[0] + v * c[1];
            let d = (at - joint.min).dot(s.n);
            match planes
                .iter_mut()
                .find(|p| p.0.dot(s.n) >= 1.0 - NORMAL_SLACK && (p.1 - d).abs() <= tol)
            {
                Some(p) => {
                    p.2 += area;
                    p.3 += at * area;
                }
                None => planes.push((s.n, d, area, at * area)),
            }
        }
    }
    planes.retain(|p| p.2 > min_area);
    let total = planes.iter().map(|p| p.2).sum();
    let largest = planes.iter().max_by(|x, y| x.2.total_cmp(&y.2))?;
    Some(Shared {
        total,
        planes: planes.len(),
        normal: largest.0,
        at: largest.3 / largest.2,
    })
}
