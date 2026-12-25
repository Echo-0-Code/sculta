//! `shell` / `solidify` walls are `thickness` thick at polyhedral corners.
#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use sculta_core::Scene;
use sculta_lang::{eval_script, Dialect};

fn volume(script: &str) -> f64 {
    let mut scene = Scene::new();
    scene.strict_manifold = true;
    let obs = eval_script(&mut scene, Dialect::Pipe, script).unwrap();
    assert!(obs.ok, "{script}: {}", obs.text);
    scene.get_part("a").expect("part a").signed_volume()
}

#[test]
fn boolean_built_parts_have_uniform_walls() {
    // Outer volume minus the exact inward offset (matches OpenCASCADE's sharp-join offset).
    for (part, want) in [
        ("box(4,4,2) | add(box(2,2,2, at=(0,0,2)))", 40.0 - 3.8 * 3.8 * 1.8 - 1.8 * 1.8 * 2.0),
        ("box(4,2,2) | cut(box(2,3,2, at=(2,0,1)))", 14.0 - (2.8 * 1.8 + 1.0 * 0.8) * 1.8),
    ] {
        for op in ["shell(0.1, open_top=false)", "solidify(0.1)"] {
            let got = volume(&format!("a = {part} | {op}"));
            assert!((got - want).abs() < 1e-6, "{part} | {op}: {got} != {want}");
        }
    }
}

#[test]
fn solidify_matches_shell_on_a_sharp_cornered_prism() {
    // Triangle (0,0),(4,0),(2,1): inradius r = 4 / perimeter, inner triangle scales by 1 - t/r.
    let k = 1.0 - 0.1 * (4.0 + 2.0 * 5f64.sqrt()) / 4.0;
    let want = 4.0 - 2.0 * k * k * 1.8;
    for op in ["shell(0.1, open_top=false)", "solidify(0.1)"] {
        let got = volume(&format!("a = extrude2d([(0,0),(4,0),(2,1)], 0, 2) | {op}"));
        assert!((got - want).abs() < 1e-6, "{op}: {got} != {want}");
    }
}
