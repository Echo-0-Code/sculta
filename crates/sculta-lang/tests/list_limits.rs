//! List limits (#116): long plain lists for `inst()` placements, short lists of solids.

use sculta_core::Scene;
use sculta_lang::{eval_script, Dialect};

fn eval(src: &str) -> (Scene, Result<(), String>) {
    let mut s = Scene::new();
    s.strict_manifold = true;
    let r = eval_script(&mut s, Dialect::Pipe, src).map(|_| ());
    (s, r)
}

fn err(src: &str) -> String {
    eval(src).1.expect_err(src)
}

#[test]
fn thousands_of_instances_share_one_mesh() {
    let (s, r) = eval(
        "_d = box(0.1, 0.1, 0.1)\n\
         rain = inst(_d, at=[(rand(i,1)*9, rand(i,2)*16, rand(i,3)*96) for i in range(5000)])",
    );
    r.expect("5000 instances");
    assert_eq!(s.total_instance_count(), 5000);
    let glb = s.export_scene_glb_bytes(true).expect("glb");
    let len = u32::from_le_bytes([glb[12], glb[13], glb[14], glb[15]]) as usize;
    let json = String::from_utf8_lossy(&glb[20..20 + len]);
    assert_eq!(json.matches("\"primitives\"").count(), 1, "one shared mesh");
}

#[test]
fn a_long_comprehension_of_solids_is_refused() {
    for src in [
        "a = [box(1, 1, 1) for i in range(5000)]",
        "a = [(box(1, 1, 1), 1) for i in range(5000)]",
        "a = [box(1, 1, 1) for i in range(30) for j in range(30)]",
        "a = [i for i in range(400)]\nm = [box(1, 1, 1) for i in a] + [box(1, 1, 1) for i in a]",
    ] {
        let e = err(src);
        assert!(e.contains("limit (512)"), "{src}: {e}");
    }
    let e = err("a = [box(1, 1, 1) for i in range(5000)]");
    assert!(e.contains("inst(shape, at=[...])"), "{e}");
    let e = err("a = box(9, 9, 1) | cut(cyl(0.1, 3), at=[(i, 0, 0) for i in range(513)])");
    assert!(e.contains("exceeds limit (512)"), "{e}");
}

#[test]
fn limits_count_all_for_clauses_together() {
    let e = err("a = [0 for i in range(10000) for j in range(10000)]");
    assert!(e.contains("more than 10000 results"), "{e}");
    let e = err("a = [[i for i in range(10000)] for j in range(10000)]");
    assert!(e.contains("iterations exceed limit (40000)"), "{e}");
    let e = err("a = [i for i in range(10001)]");
    assert!(e.contains("exceeds limit (10000)"), "{e}");
}

#[test]
fn copying_a_long_list_each_step_is_bounded() {
    let e = err("v = [(i, i, i) for i in range(10000)]\nw = [len(v) for i in range(10000)]");
    assert!(e.contains("copied too often"), "{e}");
    // A loop variable that shadows the list moves it aside instead of copying it.
    eval("v = [(i, i, i) for i in range(10000)]\nw = [v for i in range(10000) for v in [1]]")
        .1
        .expect("shadowed list is not copied");
}

#[test]
fn a_lowered_list_limit_applies() {
    let mut s = Scene::new();
    s.max_list_items = 512;
    let e = eval_script(&mut s, Dialect::Pipe, "a = [i for i in range(513)]")
        .expect_err("over the lowered limit");
    assert!(e.contains("exceeds limit (512)"), "{e}");
}
