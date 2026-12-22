//! `fracture()` cuts a closed part into watertight Voronoi chunks for game destruction.
use sculta_core::Scene;
use sculta_lang::{eval_script, Dialect};

fn frags(s: &Scene, base: &str) -> Vec<String> {
    let prefix = format!("{base}_frag");
    s.part_names().into_iter().filter(|n| n.starts_with(&prefix)).collect()
}

#[test]
fn a_concave_part_breaks_into_closed_chunks_that_hold_its_volume() {
    let mut s = Scene::new();
    eval_script(
        &mut s,
        Dialect::Pipe,
        "wall = box(2, 2, 1) | cut(box(1, 1, 2), at=(0.5, 0.5, 0)) | mat(\"stone\", color=(0.7,0.7,0.7))\n\
         fracture(\"wall\", n=9, seed=3, inner=(0.3,0.3,0.3))",
    )
    .expect("fracture must evaluate");
    let names = frags(&s, "wall");
    assert!(names.len() >= 6, "{} chunks", names.len());
    let mut sum = 0.0;
    for n in &names {
        let m = s.get_part(n).unwrap();
        let inv = sculta_core::invariants::MeshInvariants::compute(m);
        assert!(inv.watertight && inv.non_manifold_edges == 0, "{n} is not closed");
        assert_eq!(s.part_group(n), Some("wall_frags"));
        // The outside keeps the part's material; cut faces use the inner one.
        let inner = m.materials.iter().position(|x| x.name == "stone_inner").expect("inner material") as u16;
        assert!(m.faces.iter().any(|f| f.has_tag("inner") && f.mat_id == inner));
        assert!(m.faces.iter().all(|f| f.has_tag("inner") == (f.mat_id == inner)));
        sum += m.signed_volume();
    }
    let whole = s.get_part("wall").unwrap().signed_volume();
    assert!((sum - whole).abs() < whole * 1e-6, "chunks hold {sum} of {whole}");
}

#[test]
fn fracture_checks_its_arguments() {
    let mut s = Scene::new();
    assert!(eval_script(&mut s, Dialect::Pipe, "fracture(box(1,1,1))").is_err());
    assert!(eval_script(&mut s, Dialect::Pipe, "fracture(box(1,1,1), name=\"b\", n=1)").is_err());
    assert!(eval_script(&mut s, Dialect::Pipe, "fracture(box(1,1,1), name=\"b\", n=4, stretch=40)").is_err());
    eval_script(&mut s, Dialect::Pipe, "fracture(box(1,1,1), name=\"b\", n=4, seed=2, at=(0.4,0,0))").unwrap();
    assert!(!frags(&s, "b").is_empty());
}

#[test]
fn a_pane_breaks_radially_like_glass() {
    let mut s = Scene::new();
    eval_script(
        &mut s,
        Dialect::Pipe,
        "pane = box(1.0, 0.006, 1.2) | mat(\"glass\", color=(0.75,0.86,0.9,0.25))\n\
         fracture(\"pane\", n=30, seed=2, pattern=\"radial\", at=(0.15,0,0.2))",
    )
    .expect("radial fracture must evaluate");
    let names = frags(&s, "pane");
    assert!(names.len() >= 15, "{} chunks", names.len());
    let whole = s.get_part("pane").unwrap();
    let thick = whole.aabb().size().y;
    let mut sum = 0.0;
    for n in &names {
        let m = s.get_part(n).unwrap();
        let inv = sculta_core::invariants::MeshInvariants::compute(m);
        assert!(inv.watertight && inv.non_manifold_edges == 0, "{n} is not closed");
        // Each piece is a slice through the glass.
        assert!((m.aabb().size().y - thick).abs() < 1e-9);
        sum += m.signed_volume();
    }
    assert!((sum - whole.signed_volume()).abs() < whole.signed_volume() * 1e-6);
    assert!(eval_script(&mut s, Dialect::Pipe, "fracture(box(1,1,1), name=\"q\", pattern=\"cubes\")").is_err());
}
