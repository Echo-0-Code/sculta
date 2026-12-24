//! `uv_project`: chosen faces land in the chosen rectangle.

#![allow(clippy::unwrap_used, reason = "test helpers outside #[test] functions unwrap too")]

use sculta_core::{math::Vec3, Scene};
use sculta_lang::{eval_script_typed, Dialect};

fn uvs(script: &str) -> Vec<Vec<[f32; 2]>> {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, script).expect("script evaluates");
    scene.get_part("a").unwrap().faces.iter().map(|f| f.uvs.clone()).collect()
}

fn bounds(faces: &[Vec<[f32; 2]>]) -> [f32; 4] {
    faces.iter().flatten().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, uv| {
        [b[0].min(uv[0]), b[1].min(uv[1]), b[2].max(uv[0]), b[3].max(uv[1])]
    })
}

fn placed(faces: Vec<Vec<[f32; 2]>>) -> Vec<Vec<[f32; 2]>> {
    faces.into_iter().filter(|f| !f.is_empty()).collect()
}

#[test]
fn only_the_selected_face_is_placed_and_fills_the_rect() {
    let faces = placed(uvs(r#"a = box(2,1,1) | uv_project((0.25, 0.5, 0.75, 1.0), "top")"#));
    assert_eq!(faces.len(), 1);
    assert_eq!(bounds(&faces), [0.25, 0.5, 0.75, 1.0]);
}

#[test]
fn keep_aspect_centres_and_quarter_turns_swap_the_sides() {
    let keep = placed(uvs(r#"a = box(2,1,1) | uv_project(faces="top", fit="keep")"#));
    assert_eq!(bounds(&keep), [0.0, 0.25, 1.0, 0.75]);
    let turned = placed(uvs(r#"a = box(2,1,1) | uv_project(faces="top", fit="keep", rotate=90)"#));
    assert_eq!(bounds(&turned), [0.25, 0.0, 0.75, 1.0]);
}

#[test]
fn a_cylinder_wraps_once_and_bad_input_is_an_error() {
    let faces = placed(uvs(r#"a = cyl(0.5, 2, segs=8) | uv_project(faces="sides", project="cylinder")"#));
    assert_eq!(faces.len(), 8);
    assert_eq!(bounds(&faces), [0.0, 0.0, 1.0, 1.0]);
    // No face stretches the whole way across the seam.
    assert!(faces.iter().all(|f| bounds(std::slice::from_ref(f))[2] - bounds(std::slice::from_ref(f))[0] < 0.2));
    for bad in [
        r#"a = box(1,1,1) | uv_project((1,0,0,1))"#,
        r#"a = box(1,1,1) | uv_project(faces="tag:nothing")"#,
        r#"a = box(1,1,1) | uv_project(rotate=45)"#,
    ] {
        let mut scene = Scene::new();
        assert!(eval_script_typed(&mut scene, Dialect::Pipe, bad).is_err(), "{bad}");
    }
}

#[test]
fn end_caps_do_not_shrink_a_cylinder_wrap() {
    let faces = placed(uvs(r#"a = cyl(0.5, 2, segs=8) | uv_project(project="cylinder")"#));
    let sides: Vec<_> = faces.iter().filter(|f| f.len() == 4).cloned().collect();
    assert_eq!(bounds(&sides), [0.0, 0.0, 1.0, 1.0]);
    assert_eq!(bounds(&faces), [0.0, 0.0, 1.0, 1.0]);
}

/// Every corner's UV matches the longitude and latitude of its position, up to whole turns in u.
fn assert_globe(script: &str, centre: Vec3, pole: Vec3, side: Vec3) {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, script).expect("script evaluates");
    let mesh = scene.get_part("a").unwrap();
    let front = side.cross(pole);
    let mut checked = 0;
    for face in mesh.faces.iter().filter(|f| !f.uvs.is_empty()) {
        for (&v, uv) in face.verts.iter().zip(&face.uvs) {
            let d = mesh.verts[v] - centre;
            let off = (d - pole * d.dot(pole)).len();
            let latitude = d.dot(pole).atan2(off).to_degrees();
            assert!((f64::from(uv[1]) - (0.5 + latitude / 180.0)).abs() < 1e-5, "{script}: v {uv:?}");
            if off > 1e-6 {
                let u = 0.5 + d.dot(side).atan2(d.dot(front)) / std::f64::consts::TAU;
                let gap = f64::from(uv[0]) - u;
                assert!((gap - gap.round()).abs() < 1e-5, "{script}: u {uv:?} wants {u}");
                checked += 1;
            }
        }
        let us = face.uvs.iter().map(|uv| uv[0]);
        let width = us.clone().fold(f32::MIN, f32::max) - us.fold(f32::MAX, f32::min);
        let away_from_poles = face.uvs.iter().all(|uv| (0.1..0.9).contains(&uv[1]));
        assert!(!away_from_poles || width < 0.3, "{script}: a face is torn across the seam: {:?}", face.uvs);
    }
    assert!(checked > 100, "{script}");
}

#[test]
fn a_sphere_maps_longitude_and_latitude_about_its_centre() {
    let ball = r#"a = sphere(1, segs=31, rings=16) | uv_project(project="sphere")"#;
    assert_globe(ball, Vec3::ZERO, Vec3::Z, Vec3::X);
    let moved = r#"a = sphere(1, segs=32, rings=16, at=(3,1,2)) | uv_project(project="sphere", axis="x")"#;
    // Around X the front is still -Y, so u grows towards -Z.
    assert_globe(moved, Vec3::new(3.0, 1.0, 2.0), Vec3::X, -Vec3::Z);
    let flipped = r#"a = sphere(1, segs=32, rings=16) | uv_project(project="sphere", axis="-z")"#;
    assert_globe(flipped, Vec3::ZERO, -Vec3::Z, -Vec3::X);
    let off = r#"a = sphere(1, segs=32, rings=16) | uv_project(project="sphere", origin=(0.2,0.1,0.05))"#;
    assert_globe(off, Vec3::new(0.2, 0.1, 0.05), Vec3::Z, Vec3::X);
}

#[test]
fn a_bitten_sphere_keeps_the_same_mapping() {
    let bitten = r#"b = sphere(1, segs=32, rings=16, at=(3,1,2))
c = sphere(0.6, segs=24, rings=12, at=(4,1,2.2))
a = diff(b, c) | uv_project(project="sphere")"#;
    assert_globe(bitten, Vec3::new(3.0, 1.0, 2.0), Vec3::Z, Vec3::X);
}

#[test]
fn pole_corners_take_the_middle_of_their_triangle_and_the_range_is_not_fitted() {
    let faces = placed(uvs(r#"a = sphere(1, segs=16, rings=8) | uv_project(project="sphere")"#));
    let poles: Vec<_> = faces.iter().filter(|f| f.iter().any(|uv| uv[1] == 0.0 || uv[1] == 1.0)).collect();
    assert_eq!(poles.len(), 32);
    for face in poles {
        let (tip, rim): (Vec<[f32; 2]>, Vec<[f32; 2]>) = face.iter().partition(|uv| uv[1] == 0.0 || uv[1] == 1.0);
        assert!((tip[0][0] - (rim[0][0] + rim[1][0]) * 0.5).abs() < 1e-6, "{face:?}");
    }
    // A dome keeps the top half of the image instead of stretching to fill it.
    let dome = placed(uvs(
        r#"a = sphere(1, segs=32, rings=16) | bisect(normal=(0,0,1), offset=0.0, clear_inner=true) | uv_project(project="sphere", origin=(0,0,0))"#,
    ));
    assert!(bounds(&dome)[1] > 0.4, "{:?}", bounds(&dome));
    let mut scene = Scene::new();
    let bad = r#"a = sphere(1) | uv_project(project="cylinder", origin=(0,0,0))"#;
    assert!(eval_script_typed(&mut scene, Dialect::Pipe, bad).is_err());
}
