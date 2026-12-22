//! Regression: `sculta-gamedev check` on a compiled GLB with a collider and LODs must audit only the
//! LOD0 render mesh. Before `audit_game_glb` existed, the GLB went through the merged-mesh path and
//! the collider + LOD1 + LOD2 copies were counted (36 tris, 18 non-manifold edges for a 12-tri box).

use sculta_core::primitives::make_box;
use sculta_core::Scene;
use sculta_gamedev::qa::audit_game_glb;
use sculta_gamedev::{compile_game_scene, ColliderKind, CompileOptions, GameEngine, QaOptions};

#[test]
fn qa_glb_audit_ignores_collider_and_lod_nodes() {
    let mut scene = Scene::new();
    scene.set_part("crate", make_box(1.0, 1.0, 1.0, 1)).expect("part");

    let mut opts = CompileOptions::for_engine(GameEngine::Godot, "crate");
    opts.lod_ratios = vec![0.5, 0.25];
    opts.collider = Some(ColliderKind::Box);
    let asset = compile_game_scene(&scene, &opts).expect("compile with lods + collider");

    let report = audit_game_glb(&asset.glb, &QaOptions::for_engine(GameEngine::Godot)).expect("qa glb");
    assert_eq!(report.stats.triangles, 12, "only LOD0 should be counted");
    assert_eq!(report.stats.non_manifold_edges, 0);
    assert!(report.passed, "checks: {:?}", report.checks);
}
