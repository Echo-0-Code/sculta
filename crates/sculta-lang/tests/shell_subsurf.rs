//! `subsurf` after an open-top `shell` folds the walls through each other; the error has to
//! name the order that works.
use sculta_core::Scene;
use sculta_lang::pipeline::eval_pipe;

fn strict(src: &str) -> Result<(), String> {
    let mut scene = Scene::new();
    scene.strict_manifold = true;
    eval_pipe(&mut scene, src)
}

#[test]
fn subsurf_after_shell_names_the_working_order() {
    for part in ["cyl(0.5, 1)", "box(1, 1, 1)"] {
        let err = strict(&format!("c = {part} | shell(0.005) | subsurf(2)")).expect_err("folds");
        assert!(err.contains("subsurf(2, crease=true) | shell(t)"), "{err}");
        for t in [0.001, 0.005, 0.02] {
            strict(&format!("c = {part} | subsurf(2, crease=true) | shell({t})")).expect("remedy");
        }
    }
}
