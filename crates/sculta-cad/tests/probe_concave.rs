//! Probing a concave face must never return a point off the part, whichever
//! vertex the face starts at.

use sculta_cad::{probe_mesh_surface, verify_anchors, AnchorStatus, NamedAnchor};
use sculta_core::math::Vec3;
use sculta_core::primitives::make_extrude_2d;
use sculta_core::Scene;

/// A 6 x 4 rectangle with a 4 x 3 corner removed.
const L: [(f64, f64); 6] = [
    (6.0, 0.0),
    (6.0, 1.0),
    (2.0, 1.0),
    (2.0, 4.0),
    (0.0, 4.0),
    (0.0, 0.0),
];
const HEIGHT: f64 = 6.0;

fn segment_distance(x: f64, y: f64, a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (x - a.0 - t * dx).hypot(y - a.1 - t * dy)
}

/// Exact distance to the surface of the L prism, independent of any triangulation.
fn surface_distance(p: Vec3) -> f64 {
    let outline = (0..L.len())
        .map(|i| segment_distance(p.x, p.y, L[i], L[(i + 1) % L.len()]))
        .fold(f64::INFINITY, f64::min);
    let in_cap = (p.x >= 0.0 && p.x <= 6.0 && p.y >= 0.0 && p.y <= 1.0)
        || (p.x >= 0.0 && p.x <= 2.0 && p.y >= 0.0 && p.y <= 4.0);
    let wall = outline.hypot(p.z - p.z.clamp(0.0, HEIGHT));
    let flat = if in_cap { 0.0 } else { outline };
    let cap = flat.hypot(p.z.abs().min((p.z - HEIGHT).abs()));
    wall.min(cap)
}

#[test]
fn concave_probe_ignores_the_start_vertex() {
    for shift in 0..L.len() {
        let mut pts = L;
        pts.rotate_left(shift);
        let mesh = make_extrude_2d(&pts, 0.0, HEIGHT, 1).unwrap();

        // Half-unit grid inside, outside and on the part, notch included.
        for ix in -2..=14 {
            for iy in -2..=10 {
                for iz in -2..=14 {
                    let q = [0.5 * ix as f64, 0.5 * iy as f64, 0.5 * iz as f64];
                    let hit = probe_mesh_surface("pad", &mesh, q).unwrap();
                    let want = surface_distance(Vec3::new(q[0], q[1], q[2]));
                    let c = hit.closest_point;
                    let off = surface_distance(Vec3::new(c[0], c[1], c[2]));
                    assert!(
                        (hit.distance - want).abs() < 1e-9 && off < 1e-9,
                        "shift {shift}, query {q:?}: distance {} (want {want}), closest {c:?}",
                        hit.distance
                    );
                }
            }
        }

        // Away from edges the nearest face is unique, so tag and normal are too.
        for (q, tag, normal) in [
            ([5.0, 0.5, 7.0], "top", [0.0, 0.0, 1.0]),
            ([1.0, 3.0, -1.0], "bottom", [0.0, 0.0, -1.0]),
            ([4.0, 1.25, 3.0], "side", [0.0, 1.0, 0.0]),
        ] {
            let hit = probe_mesh_surface("pad", &mesh, q).unwrap();
            assert_eq!(hit.face_tag.as_deref(), Some(tag), "shift {shift}");
            assert_eq!(hit.normal, normal, "shift {shift}");
        }

        // An anchor floating over the removed corner is not on the part.
        let mut scene = Scene::new();
        scene.set_part("pad", mesh).unwrap();
        let anchor = NamedAnchor {
            name: "notch".into(),
            part: None,
            point: [4.0, 2.5, HEIGHT],
            expected_normal: None,
        };
        let check = &verify_anchors(&scene, &[anchor], 0.25, 5.0, 10.0)[0];
        assert_eq!(check.status, AnchorStatus::Drifted, "shift {shift}");
        assert!((check.displacement - 1.5).abs() < 1e-9, "shift {shift}");
    }
}
