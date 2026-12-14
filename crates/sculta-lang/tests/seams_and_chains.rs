//! Chosen UV seams, and IK over more than two bones.

#![allow(clippy::unwrap_used, reason = "test helpers outside #[test] functions unwrap too")]

use sculta_core::math::Vec3;
use sculta_core::Scene;
use sculta_lang::{eval_script_typed, Dialect};

fn run(script: &str) -> Scene {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, script).expect("script evaluates");
    scene
}

/// Number of UV islands: faces joined where an edge has the same UVs on both sides.
fn charts(script: &str) -> usize {
    let scene = run(script);
    let mesh = scene.get_part("a").unwrap();
    let key = |f: usize, k: usize| {
        let face = &mesh.faces[f];
        (face.verts[k], (face.uvs[k][0] * 1e5).round() as i64, (face.uvs[k][1] * 1e5).round() as i64)
    };
    let mut parent: Vec<usize> = (0..mesh.faces.len()).collect();
    fn root(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            i = p[i];
        }
        i
    }
    let mut seen = std::collections::BTreeMap::new();
    for (f, face) in mesh.faces.iter().enumerate() {
        let n = face.verts.len();
        for k in 0..n {
            let (a, b) = (key(f, k), key(f, (k + 1) % n));
            if let Some(&g) = seen.get(&(a.min(b), a.max(b))) {
                let (x, y) = (root(&mut parent, f), root(&mut parent, g));
                parent[x] = y;
            } else {
                seen.insert((a.min(b), a.max(b)), f);
            }
        }
    }
    (0..mesh.faces.len()).filter(|&f| root(&mut parent, f) == f).count()
}

#[test]
fn seams_cut_only_where_asked() {
    let ball = "a = sphere(1, segs=16, rings=12)";
    assert_eq!(charts(&format!("{ball} | unwrap(seams=[(0, 0, 0, 0, 0, 1)])")), 2);
    assert_eq!(charts(&format!("{ball} | unwrap(seams=[(0, 0, 0, 0, 0, 1), (0, 0, 0, 1, 0, 0)])")), 4);
    assert_eq!(charts("a = box(1,1,1) | unwrap(islands=[\"top\"])"), 2);
}

#[test]
fn a_five_bone_tail_lands_its_tip_on_the_target() {
    let mut script = String::from("bone(\"T0\", \"\", (0,0,0), (0.2,0,0))\n");
    for i in 1..5 {
        script += &format!("bone(\"T{i}\", \"T{}\", ({:.1},0,0), ({:.1},0,0))\n", i - 1, 0.2 * i as f64, 0.2 * (i + 1) as f64);
    }
    script += "reach(\"curl\", \"T4\", (0.3, 0.1, 0.4), bend=(0,0,1), chain=5)\n";
    let scene = run(&script);
    let pose = &scene.rig.poses["curl"];
    // Forward kinematics by hand: each turn is about the model axes, after the parents'.
    let apply = |m: &[[f64; 3]; 3], v: Vec3| v.mul_mat3(m);
    let mut tip = Vec3::new(0.0, 0.0, 0.0);
    let mut turns: Vec<[[f64; 3]; 3]> = Vec::new();
    for i in 0..5 {
        let r = &pose[&format!("T{i}")];
        turns.push(Vec3::euler_xyz_deg_matrix(r[0], r[1], r[2]));
        let mut bone = Vec3::new(0.2, 0.0, 0.0);
        for m in turns.iter().rev() {
            bone = apply(m, bone);
        }
        tip += bone;
    }
    assert!((tip - Vec3::new(0.3, 0.1, 0.4)).len() < 1e-4, "{tip:?}");
}
