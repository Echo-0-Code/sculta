//! `terrain()` height field ground, its shaping ops and `ground_z()` (#115).

use sculta_core::math::Vec3;
use sculta_core::{MeshInvariants, PolyMesh, Scene};
use sculta_lang::{eval_script, Dialect};

fn eval(script: &str) -> Scene {
    let mut s = Scene::new();
    s.strict_manifold = true;
    let obs = eval_script(&mut s, Dialect::Pipe, script)
        .unwrap_or_else(|e| panic!("script failed:\n{script}\nerr: {e}"));
    assert!(obs.ok, "expected ok observation, got: {}", obs.text);
    s
}

fn eval_err(script: &str) -> String {
    let mut s = Scene::new();
    eval_script(&mut s, Dialect::Pipe, script).expect_err("script should fail")
}

fn part<'a>(s: &'a Scene, name: &str) -> &'a PolyMesh {
    s.get_part(name).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// Height of the mesh surface under (x, y), found by casting a ray down every triangle, without
/// using tags or `ground_z`.
fn ray_down(m: &PolyMesh, x: f64, y: f64) -> f64 {
    let mut best = f64::NEG_INFINITY;
    let origin = Vec3::new(x, y, 1000.0);
    let dir = Vec3::new(0.0, 0.0, -1.0);
    for f in &m.faces {
        for k in 1..f.verts.len() - 1 {
            let (a, b, c) = (m.verts[f.verts[0]], m.verts[f.verts[k]], m.verts[f.verts[k + 1]]);
            let (e1, e2) = (b - a, c - a);
            let p = dir.cross(e2);
            let det = e1.dot(p);
            if det.abs() < 1e-12 {
                continue;
            }
            let t = origin - a;
            let u = t.dot(p) / det;
            let q = t.cross(e1);
            let v = dir.dot(q) / det;
            if u >= -1e-9 && v >= -1e-9 && u + v <= 1.0 + 1e-9 {
                best = best.max(1000.0 - e2.dot(q) / det);
            }
        }
    }
    best
}

fn assert_closed(m: &PolyMesh) {
    let inv = MeshInvariants::compute(m);
    assert!(inv.watertight && inv.non_manifold_edges == 0 && inv.boundary_edges == 0);
    assert_eq!(inv.genus, 0);
}

const HILLS: &str = "g = terrain(size=(40, 60), cells=(40, 60), noise=[(0.08, 3), (0.3, 0.4)], seed=4)";

#[test]
fn terrain_is_a_closed_grid_with_metre_uvs() {
    let s = eval(HILLS);
    let m = part(&s, "g");
    assert_closed(m);
    let ground: Vec<_> = m.faces.iter().filter(|f| f.has_tag("ground")).collect();
    assert_eq!(ground.len(), 40 * 60 * 2);
    // Walls (one quad per rim edge) and a fanned base.
    assert_eq!(m.faces.len(), ground.len() + 2 * 2 * (40 + 60));
    for f in &ground {
        for (uv, &v) in f.uvs.iter().zip(&f.verts) {
            assert!((f64::from(uv[0]) - (m.verts[v].x + 20.0)).abs() < 1e-5);
            assert!((f64::from(uv[1]) - (m.verts[v].y + 30.0)).abs() < 1e-5);
        }
    }
    let mm = eval("units(\"mm\")\ng = terrain(size=(4000, 4000), cells=(2, 2))");
    let u = part(&mm, "g").faces.iter().flat_map(|f| &f.uvs).map(|uv| uv[0]).fold(0.0f32, f32::max);
    let v = part(&mm, "g").faces.iter().filter(|f| f.has_tag("ground")).flat_map(|f| &f.uvs);
    assert!((v.map(|uv| uv[0]).fold(0.0f32, f32::max) - 4.0).abs() < 1e-5, "4000 mm is 4 m, got {u}");
}

#[test]
fn terrain_seed_decides_the_heights() {
    let verts = |script: &str| {
        let s = eval(script);
        part(&s, "g").verts.iter().map(|v| v.z.to_bits()).collect::<Vec<_>>()
    };
    assert_eq!(verts(HILLS), verts(HILLS));
    assert_ne!(verts(HILLS), verts(&HILLS.replace("seed=4", "seed=5")));
    assert_ne!(verts(HILLS), verts(&HILLS.replace("seed=4", "seed=4, ridged=true")));
}

#[test]
fn flatten_levels_the_whole_strip_and_keeps_the_solid_closed() {
    let script = format!("{HILLS}\n  | flatten(path=[(-9, -25), (3, 0), (-2, 22)], width=3, z=-6)");
    let s = eval(&script);
    let m = part(&s, "g");
    assert_closed(m);
    let path = [(-9.0, -25.0), (3.0, 0.0), (-2.0, 22.0)];
    let mut worst = 0.0f64;
    for seg in path.windows(2) {
        let ((ax, ay), (bx, by)): ((f64, f64), (f64, f64)) = (seg[0], seg[1]);
        let len = (bx - ax).hypot(by - ay);
        for i in 0..=100 {
            for off in [-1.5, -0.7, 0.0, 0.7, 1.5] {
                let t = f64::from(i) / 100.0;
                let x = ax + (bx - ax) * t - (by - ay) / len * off;
                let y = ay + (by - ay) * t + (bx - ax) / len * off;
                worst = worst.max((ray_down(m, x, y) + 6.0).abs());
            }
        }
    }
    assert!(worst < 1e-9, "flatness error {worst}");
}

#[test]
fn raise_and_dig_move_the_ground_and_the_base_follows() {
    let flat = "g = terrain(size=(20, 20), cells=(20, 20), skirt=0.5)";
    let s = eval(&format!("{flat} | raise(at=(0, 0), radius=5, height=2)"));
    assert!((ray_down(part(&s, "g"), 0.0, 0.0) - 2.0).abs() < 1e-12);
    assert!(ray_down(part(&s, "g"), 8.0, 0.0).abs() < 1e-12);
    let s = eval(&format!("{flat} | dig(at=(2, 0), radius=4, depth=3)"));
    let m = part(&s, "g");
    assert_closed(m);
    assert!((ray_down(m, 2.0, 0.0) + 3.0).abs() < 1e-12);
    // The hole is deeper than the skirt, so the base moves down and stays 0.5 under it.
    assert!((m.aabb().min.z + 3.5).abs() < 1e-12, "{:?}", m.aabb());
}

#[test]
fn ground_z_matches_the_mesh_surface() {
    let script = format!("{HILLS}\n  | dig(at=(3, 4), radius=6, depth=2)\n  | move(1, 2, 3)");
    let mut lines = script.clone();
    let spots: Vec<(f64, f64)> = (0..60)
        .map(|i| (-18.0 + f64::from(i) * 0.61, -27.0 + f64::from(i * 17 % 60) * 0.93))
        .collect();
    for (i, (x, y)) in spots.iter().enumerate() {
        lines.push_str(&format!("\np{i} = box(0.1, 0.1, 0.1, at=({x}, {y}, ground_z(g, {x}, {y})))"));
    }
    let s = eval(&lines);
    let m = part(&s, "g");
    for (i, &(x, y)) in spots.iter().enumerate() {
        let z = part(&s, &format!("p{i}")).aabb().center().z;
        assert!((z - ray_down(m, x, y)).abs() < 1e-9, "({x}, {y}): {z} vs {}", ray_down(m, x, y));
    }
    assert!(eval_err(&format!("{HILLS}\nz = ground_z(g, 500, 0)")).contains("not over"));
}

#[test]
fn ground_color_follows_slope_and_reaches_the_glb() {
    let s = eval(
        "g = terrain(size=(20, 20), cells=(40, 40), skirt=1) | raise(at=(0, 0), radius=5, height=6)\n  | ground_color(low=(0, 1, 0), high=(0, 1, 0), steep=(1, 0, 0), slope=(20, 30))",
    );
    let m = part(&s, "g");
    let colour_at = |x: f64, y: f64| {
        m.faces
            .iter()
            .filter(|f| f.has_tag("ground"))
            .flat_map(|f| f.verts.iter().zip(&f.colors))
            .find(|(&v, _)| (m.verts[v].x - x).abs() < 1e-9 && (m.verts[v].y - y).abs() < 1e-9)
            .map(|(_, c)| [c[0], c[1], c[2]])
    };
    assert_eq!(colour_at(8.0, 8.0), Some([0.0, 1.0, 0.0]), "level ground");
    assert_eq!(colour_at(2.5, 0.0), Some([1.0, 0.0, 0.0]), "side of the mound");
    assert!(m.faces.iter().all(|f| f.colors.len() == f.verts.len()));
    let glb = sculta_core::export::write_glb_bytes(m, true).expect("glb");
    assert!(glb.windows(7).any(|w| w == b"COLOR_0"));
}

#[test]
fn terrain_arguments_are_checked() {
    assert!(eval_err("g = terrain()").contains("size="));
    assert!(eval_err("g = terrain(size=(0, 4))").contains("size"));
    assert!(eval_err("g = terrain(size=(4, 4), cells=(1000, 1000))").contains("250000"));
    assert!(eval_err("g = terrain(size=(4, 4), cells=(2.5, 4))").contains("cells x"));
    assert!(eval_err("g = terrain(size=(4, 4), noise=[0.1, 2])").contains("pair"));
    assert!(eval_err("g = terrain(size=(4, 4), skirt=-1)").contains("skirt"));
    assert!(eval_err("g = box(1, 1, 1) | flatten(path=[(0, 0)], width=1, z=0)").contains("ground"));
    assert!(eval_err("g = terrain(size=(4, 4)) | dig(at=(0, 0), radius=0, depth=1)").contains("radius"));
    assert!(sculta_lang::spec_topic("terrain").expect("topic").contains("ground_z"));
}
