//! `scale` and `target_height` resize a model to game units before the pivot is applied.

use sculta_core::primitives::make_box;
use sculta_gamedev::{compile_game_mesh, CompileOptions, GameEngine};

fn opts() -> CompileOptions {
    let mut o = CompileOptions::for_engine(GameEngine::Godot, "scaled");
    o.collider = None;
    o
}

#[test]
fn scale_multiplies_extent() {
    let mesh = make_box(2.0, 2.0, 4.0, 0);
    let base = compile_game_mesh(&mesh, &opts()).expect("compile").report.lod0_extent;
    let mut o = opts();
    o.scale = 0.5;
    let half = compile_game_mesh(&mesh, &o).expect("compile").report.lod0_extent;
    assert!((half / base - 0.5).abs() < 1e-9, "{half} vs {base}");
}

#[test]
fn target_height_fits_the_z_extent() {
    let mesh = make_box(2.0, 2.0, 4.0, 0);
    let mut o = opts();
    o.target_height = Some(2.0); // half the Z height, so the whole box halves
    let fitted = compile_game_mesh(&mesh, &o).expect("compile").report.lod0_extent;
    let base = compile_game_mesh(&mesh, &opts()).expect("compile").report.lod0_extent;
    assert!((fitted / base - 0.5).abs() < 1e-9);
}

#[test]
fn rejects_bad_scale() {
    let mesh = make_box(1.0, 1.0, 1.0, 0);
    let mut o = opts();
    o.scale = -1.0;
    assert!(compile_game_mesh(&mesh, &o).is_err());
}

#[test]
fn sockets_follow_scale_in_sidecars() {
    use sculta_gamedev::{build_asset_manifest, SocketSpec};
    let mesh = make_box(2.0, 2.0, 4.0, 0);
    let mut o = opts();
    o.scale = 2.0;
    o.sockets = vec![SocketSpec { name: "hand".into(), position: [1.0, 0.0, 0.0] }];
    let c = compile_game_mesh(&mesh, &o).expect("compile");
    let m = build_asset_manifest("scaled.glb", &c.report, &o.sockets, None);
    let expected = 2.0 + c.report.pivot_offset[0];
    assert!((m.sockets_yup[0].position_zup[0] - expected).abs() < 1e-9, "{:?}", m.sockets_yup[0]);
}

#[test]
fn glb_length_is_4_byte_aligned_with_odd_triangle_count() {
    use sculta_core::PolyMesh;
    let mut m = PolyMesh::new();
    let a = m.add_vert(sculta_core::math::Vec3::new(0.0, 0.0, 0.0));
    let b = m.add_vert(sculta_core::math::Vec3::new(1.0, 0.0, 0.0));
    let c = m.add_vert(sculta_core::math::Vec3::new(0.0, 1.0, 0.0));
    let _ = m.add_face(vec![a, b, c], 0, None);
    let o = opts();
    let out = compile_game_mesh(&m, &o).expect("compile");
    assert_eq!(out.glb.len() % 4, 0, "GLB length {} not 4-byte aligned", out.glb.len());
}
