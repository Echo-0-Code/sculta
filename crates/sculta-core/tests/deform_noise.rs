use sculta_core::deform::{deform_noise, fbm3};
use sculta_core::math::Vec3;
use sculta_core::primitives::make_box;

#[test]
fn noise_keeps_a_closed_mesh_closed_and_is_repeatable() {
    let mesh = make_box(2.0, 2.0, 2.0, 0);
    let a = deform_noise(&mesh, 0.3, 1.5, 4, 7, 1).expect("deforms");
    let b = deform_noise(&mesh, 0.3, 1.5, 4, 7, 1).expect("deforms");
    assert_eq!(a.verts, b.verts, "same seed, same result");
    assert_eq!(a.faces.len(), mesh.faces.len());
    let inv = sculta_core::invariants::MeshInvariants::compute(&a);
    assert!(inv.watertight && inv.non_manifold_edges == 0, "{inv:?}");
    let moved = a.verts.iter().zip(&mesh.verts).filter(|(p, q)| (**p - **q).len() > 1e-9).count();
    assert!(moved > 0, "noise moved some vertices");
    for (p, q) in a.verts.iter().zip(&mesh.verts) {
        assert!((*p - *q).len() <= 0.3 + 1e-9, "offset stays within amount");
    }
}

#[test]
fn fbm_is_centred_and_bounded() {
    let mut sum = 0.0;
    for i in 0..2000 {
        let p = Vec3::new(i as f64 * 0.37, i as f64 * 0.11, i as f64 * 0.23);
        let v = fbm3(p, 5, 1);
        assert!((-1.0..=1.0).contains(&v));
        sum += v;
    }
    assert!((sum / 2000.0).abs() < 0.1);
}

#[test]
fn noise_rejects_a_bad_scale() {
    let mesh = make_box(1.0, 1.0, 1.0, 0);
    assert!(deform_noise(&mesh, 0.1, 0.0, 4, 0, 1).is_err());
}
