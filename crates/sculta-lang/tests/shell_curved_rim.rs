//! #93: `shell(t, open_top=true)` opens a top that is not flat, such as a lofted hull's deck.

use sculta_core::Scene;
use sculta_lang::{eval_script_typed, Dialect};

/// U sections along the length (loft Z, turned to Y), with the sheer rising toward both ends.
const HULL: &str = r#"
def u(w, s) = [(-w, s), (-w * 0.97, s * 0.7), (-w * 0.92, s * 0.35), (-w * 0.75, 0.12), (-w * 0.45, 0.03), (0, 0), (w * 0.45, 0.03), (w * 0.75, 0.12), (w * 0.92, s * 0.35), (w * 0.97, s * 0.7), (w, s)]
hull = loft([(-2.0, u(0.35, 0.66)), (-1.4, u(0.62, 0.55)), (-0.7, u(0.76, 0.5)), (0, u(0.8, 0.48)), (0.7, u(0.74, 0.5)), (1.4, u(0.5, 0.58)), (2.0, u(0.08, 0.72))]) | rot(90, 0, 0)
"#;

fn eval(src: &str) -> String {
    let mut s = Scene::new();
    s.strict_manifold = true;
    let obs = eval_script_typed(&mut s, Dialect::Pipe, src).unwrap_or_else(|e| panic!("{e}"));
    obs.text
}

#[test]
fn a_lofted_hull_with_a_rising_sheer_hollows_in_one_call() {
    let solid = eval(&format!("{HULL}section(hull, 0.3)"));
    assert!(solid.contains("loops=1"), "the solid hull is one loop at mid height: {solid}");
    let out = eval(&format!("{HULL}hull = hull | shell(0.03, open_top=true)\nsection(hull, 0.3)\nsection(hull, 0.01)\nfeatures(hull)"));
    assert!(out.contains("wall_min=0.030 wall_p01=0.030 wall_med=0.030"), "even wall t: {out}");
    assert!(out.contains("WT=ok NM=0 B=0"), "{out}");
    assert!(out.contains("rim("), "the opened top is bridged by a rim: {out}");
    // Below the sheer the hull is now a wall all round (two loops), and the bottom stays closed.
    let mid = out.lines().find(|l| l.contains("z=0.300")).unwrap();
    assert!(mid.contains("loops=2"), "{mid}");
    let bottom = out.lines().find(|l| l.contains("z=0.010")).unwrap();
    assert!(bottom.contains("loops=1"), "{bottom}");
    // The bow and stern rise above midships, so the opened top is not flat.
    assert!(out.contains("size=[1.60,4.00,0.72]"), "{out}");
}

#[test]
fn a_sphere_opens_into_a_bowl() {
    let out = eval("bowl = sphere(1, segs=24) | shell(0.05, open_top=true)\nsection(bowl, 0.0)");
    assert!(out.contains("WT=ok NM=0 B=0"), "{out}");
    assert!(out.contains("loops=2"), "{out}");
}

#[test]
fn a_flat_top_is_still_opened_as_before() {
    let out = eval("cup = cyl(0.5, 1, z0=0) | shell(0.05, open_top=true)\nsection(cup, 0.5)");
    assert!(out.contains("WT=ok NM=0 B=0") && out.contains("loops=2"), "{out}");
}
