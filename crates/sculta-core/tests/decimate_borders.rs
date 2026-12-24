//! `decimate(borders=true)`: the line between two materials stays where it was.

use sculta_core::math::Vec3;
use sculta_core::mesh::Material;
use sculta_core::ops::decimate_mesh_ex;
use sculta_core::primitives::make_sphere;

/// A sphere, the top half one material and the bottom another, with the line between them
/// along the equator.
fn two_tone() -> sculta_core::mesh::PolyMesh {
    let mut mesh = make_sphere(1.0, 96, 48, 1);
    mesh.materials = vec![
        Material {
            name: "hair".into(),
            ..Material::default()
        },
        Material {
            name: "skin".into(),
            ..Material::default()
        },
    ];
    let centres: Vec<Vec3> = mesh
        .faces
        .iter()
        .map(|f| {
            f.verts
                .iter()
                .fold(Vec3::new(0.0, 0.0, 0.0), |a, &v| a + mesh.verts[v])
                * (1.0 / f.verts.len() as f64)
        })
        .collect();
    for (f, c) in mesh.faces.iter_mut().zip(centres) {
        f.mat_id = u16::from(c.z < 0.0);
    }
    mesh
}

/// How far the border's vertices stray from the plane z = 0.
fn border_spread(mesh: &sculta_core::mesh::PolyMesh) -> f64 {
    let mut worst: f64 = 0.0;
    for f in &mesh.faces {
        for g in &mesh.faces {
            if f.mat_id == g.mat_id {
                continue;
            }
            for &v in &f.verts {
                if g.verts.contains(&v) {
                    worst = worst.max(mesh.verts[v].z.abs());
                }
            }
        }
    }
    worst
}

#[test]
fn borders_hold_their_line() {
    let mesh = two_tone();
    let plain = decimate_mesh_ex(&mesh, 0.1, None, false, 2).expect("plain");
    let kept = decimate_mesh_ex(&mesh, 0.1, None, true, 2).expect("borders");
    assert!(
        kept.faces.len() < mesh.faces.len() / 4,
        "still decimates: {}",
        kept.faces.len()
    );
    let (a, b) = (border_spread(&plain), border_spread(&kept));
    assert!(b < 1e-3, "the border stays on its line: {b}");
    assert!(b <= a, "no worse than without: {b} vs {a}");
}
