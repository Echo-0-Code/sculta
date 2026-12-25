//! `extrude` of faces that point in different directions (issue 921).
#![allow(clippy::panic_in_result_fn, reason = "a failed unwrap fails the test")]

use sculta_core::Scene;
use sculta_lang::{eval_script, Dialect};

const CURVED: &str = "_g = [[(0.1*i, 0.1*j, 0.05*sin(i*0.7)*cos(j*0.6)) for j in range(6)] for i in range(5)]\n";

fn run(script: &str) -> Result<Scene, String> {
    let mut scene = Scene::new();
    scene.strict_manifold = true;
    let obs = eval_script(&mut scene, Dialect::Pipe, script)?;
    assert!(obs.ok, "{script}: {}", obs.text);
    Ok(scene)
}

fn size(scene: &Scene) -> [f64; 3] {
    let bb = scene.get_part("a").expect("part a").aabb();
    let d = bb.max - bb.min;
    [d.x, d.y, d.z]
}

#[test]
fn cancelling_normals_are_rejected_instead_of_moved_one_way() {
    for script in [
        "a = box(0.4, 0.4, 0.04) | extrude(sides, 0.05)".to_string(),
        "a = cyl(1, 2) | extrude(sides, 0.2)".to_string(),
        "a = sphere(1) | extrude(all, 0.1)".to_string(),
        format!("{CURVED}a = sheet(_g, t=0.04) | extrude(rim, 0.05)"),
    ] {
        let err = run(&script).err().unwrap_or_else(|| panic!("accepted: {script}"));
        assert!(err.contains("along=normals"), "{script}: {err}");
    }
}

#[test]
fn along_normals_grows_every_box_side_by_the_distance() {
    for along in ["normals", "\"normals\""] {
        let s = run(&format!("a = box(0.4, 0.4, 0.04) | extrude(sides, 0.05, along={along})")).unwrap();
        for (got, want) in size(&s).into_iter().zip([0.5, 0.5, 0.04]) {
            assert!((got - want).abs() < 1e-9, "{got} != {want}");
        }
        let m = s.get_part("a").unwrap();
        assert!((m.signed_volume() - 0.5 * 0.5 * 0.04).abs() < 1e-9);
    }
}

#[test]
fn along_normals_handles_corners_cylinders_and_curved_sheet_rims() {
    let s = run("a = box(1, 1, 1) | extrude(all, 0.2, along=normals)").unwrap();
    assert!(size(&s).iter().all(|d| (d - 1.4).abs() < 1e-9), "{:?}", size(&s));

    let s = run("a = cyl(1, 2) | extrude(sides, 0.2, along=normals)").unwrap();
    let [x, y, z] = size(&s);
    let want = 2.0 * (1.0 + 0.2 / (std::f64::consts::PI / 32.0).cos());
    assert!((x - want).abs() < 1e-9 && (y - want).abs() < 1e-9 && (z - 2.0).abs() < 1e-9, "{x} {y} {z}");

    let before = size(&run(&format!("{CURVED}a = sheet(_g, t=0.04)")).unwrap());
    let after = size(&run(&format!("{CURVED}a = sheet(_g, t=0.04) | extrude(rim, 0.05, along=normals)")).unwrap());
    assert!(after[0] > before[0] + 0.09 && after[1] > before[1] + 0.09, "{before:?} {after:?}");
}

#[test]
fn one_sided_selections_extrude_as_before() {
    let s = run("a = box(1, 1, 1) | extrude(top, 0.5)").unwrap();
    assert!((size(&s)[2] - 1.5).abs() < 1e-12);
}

#[test]
fn along_rejects_what_it_cannot_do() {
    for (op, needle) in [
        ("extrude(sides, -0.1, along=normals)", "distance > 0"),
        ("extrude(sides, 0, along=normals)", "distance > 0"),
        ("extrude(sides, 0.1, along=faces)", "unknown identifier"),
        ("extrude(sides, 0.1, along=top)", "along must be normals"),
        ("extrude(rim, 0.1, along=normals)", "matched 0 faces"),
    ] {
        let err = run(&format!("a = box(1, 1, 1) | {op}")).expect_err(op);
        assert!(err.contains(needle), "{op}: {err}");
    }
}
