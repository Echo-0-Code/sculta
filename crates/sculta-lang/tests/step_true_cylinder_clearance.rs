//! STEP must stay faceted when true cylinders would cross what the facets miss.

use sculta_core::boolean::{boolean_op, BoolOp};
use sculta_core::export::write_step_bytes;
use sculta_core::math::Vec3;
use sculta_core::primitives::{make_box, make_cylinder};
use sculta_core::{PolyMesh, Scene};
use sculta_lang::{eval_script, Dialect};

/// Cut 16-segment bores of radius 8 at the given XY centres from a 60 x 40 x 6 plate.
fn drilled(centres: &[(f64, f64)]) -> String {
    let mut mesh: PolyMesh = make_box(60.0, 40.0, 6.0, 1);
    for (i, &(x, y)) in centres.iter().enumerate() {
        let mut tool = make_cylinder(8.0, 20.0, 16, 2 + i as u32);
        tool.translate(Vec3::new(x, y, 0.0));
        mesh = boolean_op(&mesh, &tool, BoolOp::Difference, None, 10).expect("cut");
    }
    String::from_utf8(write_step_bytes(&mesh).expect("step")).expect("utf8")
}

fn cylinders(step: &str) -> usize {
    step.matches("=CYLINDRICAL_SURFACE(").count()
}

/// A point `d` from the origin along a facet midpoint of a 16-segment circle.
fn across_facets(d: f64) -> (f64, f64) {
    let (s, c) = 11.25_f64.to_radians().sin_cos();
    (d * c, d * s)
}

#[test]
fn separate_bores_stay_analytic() {
    assert_eq!(cylinders(&drilled(&[(0.0, 0.0), across_facets(16.5)])), 2);
    assert_eq!(cylinders(&drilled(&[(0.0, 0.0)])), 1);
}

#[test]
fn bores_whose_true_circles_overlap_are_faceted() {
    // The 16-gons are 0.2 apart here, the radius-8 circles overlap by 0.1.
    assert_eq!(cylinders(&drilled(&[(0.0, 0.0), across_facets(15.9)])), 0);
}

#[test]
fn bore_whose_true_circle_leaves_the_plate_is_faceted() {
    // Facet midpoint toward the +X wall: the 16-gon stops at 29.85, the circle reaches 30.05.
    let mut mesh = make_box(60.0, 40.0, 6.0, 1);
    let mut tool = make_cylinder(8.0, 20.0, 16, 2);
    tool.rotate_deg(0.0, 0.0, 11.25);
    tool.translate(Vec3::new(22.05, 0.0, 0.0));
    mesh = boolean_op(&mesh, &tool, BoolOp::Difference, None, 3).expect("cut");
    let step = String::from_utf8(write_step_bytes(&mesh).expect("step")).expect("utf8");
    assert_eq!(cylinders(&step), 0);
}

#[test]
fn partial_cylinders_whose_full_circles_overlap_stay_analytic() {
    // Corner fillets of a 20 x 10 plate: radius-3 axes 4 apart, but the arcs never meet.
    let mut scene = Scene::new();
    let script = "p = box(20, 10, 5) | bevel(vertical, 3, 4)";
    eval_script(&mut scene, Dialect::Pipe, script).expect("eval");
    let mesh = scene.get_part("p").expect("part");
    let step = String::from_utf8(write_step_bytes(mesh).expect("step")).expect("utf8");
    assert_eq!(cylinders(&step), 4);
}

#[test]
fn blind_bore_stopping_short_of_a_cross_bore_stays_analytic() {
    // The blind bore's floor is at z=0; the cross bore's lowest point is z=0.52.
    let mut scene = Scene::new();
    let script = "p = box(60, 40, 10) | cut(cyl(1, 90, axis=x, at=(8.496, -6.84, 1.52))) | cut(cyl(3, 10, at=(-9.37, -3.238, -5)))";
    eval_script(&mut scene, Dialect::Pipe, script).expect("eval");
    let mesh = scene.get_part("p").expect("part");
    let step = String::from_utf8(write_step_bytes(mesh).expect("step")).expect("utf8");
    assert_eq!(cylinders(&step), 2);
}
