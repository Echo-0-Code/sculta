//! Face and edge selectors must resolve the same geometry regardless of unit scale, uppercase
//! coordinate selectors must behave like lowercase ones, and large parts must keep the old tolerance.
use sculta_core::Scene;
use sculta_lang::{eval_script, Dialect};

/// Number of triangles/faces whose material is named `name`, for part `p`.
fn faces_with_material(src: &str, name: &str) -> usize {
    let mut s = Scene::new();
    eval_script(&mut s, Dialect::Pipe, src).unwrap_or_else(|e| panic!("script failed: {e}\n{src}"));
    let mesh = s.get_part("p").expect("part p");
    mesh.faces
        .iter()
        .filter(|f| mesh.materials.get(f.mat_id as usize).map(|m| m.name == name).unwrap_or(false))
        .count()
}

#[test]
fn max_z_selects_only_the_top_in_metres_and_in_millimetres() {
    let m = r#"units("m")
p = box(0.01, 0.01, 0.001) | mat("red", color=(1, 0, 0), faces="max_z")"#;
    let mm = r#"units("mm")
p = box(10, 10, 1) | mat("red", color=(1, 0, 0), faces="max_z")"#;
    // A box has 6 quad faces: the top is exactly one of them in both unit systems.
    assert_eq!(faces_with_material(m, "red"), faces_with_material(mm, "red"));
    assert_eq!(faces_with_material(mm, "red"), 1);
}

#[test]
fn uppercase_coordinate_selectors_match_lowercase() {
    for axis in ["x", "y", "z"] {
        for op in [">", "<"] {
            let lo = format!(r#"p = box(2, 2, 2) | mat("red", color=(1, 0, 0), faces="{axis}{op}0.5")"#);
            let up = format!(r#"p = box(2, 2, 2) | mat("red", color=(1, 0, 0), faces="{}{op}0.5")"#, axis.to_uppercase());
            assert_eq!(
                faces_with_material(&up, "red"),
                faces_with_material(&lo, "red"),
                "{axis}{op}0.5 differs between cases"
            );
        }
    }
    let up = r#"p = box(2, 2, 2) | mat("red", color=(1, 0, 0), faces="X>0")"#;
    assert_eq!(faces_with_material(up, "red"), 1);
}

#[test]
fn large_part_keeps_the_old_fixed_tolerance() {
    // A 100 m part with a 5 mm raised plate: max_z must pick only the plate top, not the box top
    // that sits 2.5 mm below it (a tolerance that grows with the part would pull it in).
    let src = r#"units("m")
p = box(100, 100, 10) | add(box(60, 60, 0.005, at=(0, 0, 5.0))) | mat("red", color=(1, 0, 0), faces="max_z")"#;
    let red = faces_with_material(src, "red");
    assert_eq!(red, 1, "only the plate's top face is max_z");
}

#[test]
fn top_rim_bevel_is_unit_independent() {
    let m = r#"units("m")
p = box(0.01, 0.01, 0.0005, z0=0) | add(box(0.005, 0.01, 0.0005, at=(0.0025, 0, 0.0005))) | bevel(top_rim, 0.00005)"#;
    let mm = r#"units("mm")
p = box(10, 10, 0.5, z0=0) | add(box(5, 10, 0.5, at=(2.5, 0, 0.5))) | bevel(top_rim, 0.05)"#;
    let count = |src: &str| {
        let mut s = Scene::new();
        eval_script(&mut s, Dialect::Pipe, src).expect("bevel script");
        s.get_part("p").expect("p").faces.len()
    };
    assert_eq!(count(m), count(mm));
}
