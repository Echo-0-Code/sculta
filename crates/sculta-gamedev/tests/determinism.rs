use sculta_core::Scene;
use sculta_gamedev::{compile_game_scene, ColliderKind, CompileOptions, GameEngine};
use sculta_lang::{eval_script, Dialect};

/// Every `HashMap` gets its own seed, so two compiles in one process already show any
/// output that follows iteration order.
#[test]
fn identical_compiles_write_identical_bytes() {
    let mut scene = Scene::new();
    eval_script(
        &mut scene,
        Dialect::Pipe,
        "ring = torus(0.8, 0.25)\nball = sphere(0.5) | move(0, 0, 0.9)",
    )
    .expect("eval");
    let mut opts = CompileOptions::for_engine(GameEngine::Godot, "prop");
    opts.lod_ratios = vec![0.5, 0.25];
    opts.generate_uv1 = true;
    opts.collider = Some(ColliderKind::ConvexDecomp);
    let first = compile_game_scene(&scene, &opts).expect("compile").glb;
    for _ in 0..3 {
        let again = compile_game_scene(&scene, &opts).expect("compile").glb;
        assert!(again == first, "same input, different .glb bytes");
    }
}
