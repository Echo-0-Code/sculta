use sculta_cad::NurbsSurface;
use sculta_core::math::Vec3;

fn net(n: usize) -> Vec<Vec<Vec3>> {
    (0..n)
        .map(|i| (0..n).map(|j| Vec3::new(i as f64, j as f64, 0.0)).collect())
        .collect()
}

#[test]
fn huge_knot_multiplicity_is_rejected_before_allocating() {
    // usize::MAX / 2 each would be a multi-exabyte Vec::with_capacity without the bound.
    let r = NurbsSurface::from_step_knots(
        1, 1,
        &[usize::MAX / 2, usize::MAX / 2], &[0.0, 1.0],
        &[2, 2], &[0.0, 1.0],
        net(2), None,
    );
    assert!(r.is_err());
    let r = NurbsSurface::from_step_knots(
        1, 1,
        &[1_000_000_000_000], &[0.0],
        &[2, 2], &[0.0, 1.0],
        net(2), None,
    );
    assert!(r.is_err());
}

#[test]
fn valid_step_knots_still_build() {
    let r = NurbsSurface::from_step_knots(1, 1, &[2, 2], &[0.0, 1.0], &[2, 2], &[0.0, 1.0], net(2), None);
    assert!(r.is_ok(), "{:?}", r.err());
}
