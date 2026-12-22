//! Regression: the QA gate must audit only render geometry. Collider parts (`*_col`, `*-colonly`,
//! `*-convcolonly`) duplicate the visible box and LOD>0 parts are lower-detail copies of it; summing
//! them into one mesh made a watertight 12-tri box fail as non-manifold with 36 tris.

use sculta_core::primitives::make_box;
use sculta_core::Scene;
use sculta_gamedev::{audit_game_scene, GameEngine, QaOptions};

#[test]
fn qa_scene_audit_ignores_collider_and_lod_parts() {
    let mut scene = Scene::new();
    scene.set_part("crate", make_box(1.0, 1.0, 1.0, 1)).expect("render part");
    scene.set_part("crate_LOD1", make_box(1.0, 1.0, 1.0, 1)).expect("lod1 part");
    scene.set_part("crate_LOD2", make_box(1.0, 1.0, 1.0, 1)).expect("lod2 part");
    scene
        .set_part("crate_col_01-convcolonly", make_box(1.0, 1.0, 1.0, 1))
        .expect("collider part");

    let report = audit_game_scene(&scene, &QaOptions::for_engine(GameEngine::Godot)).expect("qa");
    assert_eq!(report.stats.triangles, 12, "only the render box should be counted");
    assert_eq!(report.stats.non_manifold_edges, 0);
    assert!(report.passed, "collider/LOD parts must not fail the render-mesh checks: {:?}", report.checks);
}
