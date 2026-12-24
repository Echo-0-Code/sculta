use sculta_cine::{render_rgb, shot::Shot, Scene};
use sculta_core::primitives::make_box;

/// Grey level of the floor at world `(x, y)`, from straight above, with a lamp
/// at height 1.5 and a wall 2 m high and 8 m wide at x = 1.
fn floor_at(lamp: &str, x: f32, y: f32) -> u8 {
    let shot: Shot = serde_json::from_str(&format!(
        r#"{{"width": 200, "height": 200, "frames": [1, 1], "background": [0, 0, 0], "models": [],
          "cameras": [{{"start": 1, "lens": 50, "eye": [0, 0, 18], "target": [0, 0, 0], "up": [0, 1, 0]}}],
          "world": {{"ambient": [0.03, 0.03, 0.03]}}, "lights": [{lamp}]}}"#
    ))
    .expect("shot parses");
    shot.validate().expect("shot is valid");
    let mut scene = Scene::new();
    let mut add = |name: &str, size: [f64; 3], at: [f64; 3]| {
        let mut mesh = make_box(size[0], size[1], size[2], 0);
        for v in &mut mesh.verts {
            v.x += at[0];
            v.y += at[1];
            v.z += at[2];
        }
        scene.add_mesh(name, None, &mesh);
    };
    add("floor", [12.0, 12.0, 0.1], [0.0, 0.0, -0.05]);
    add("wall", [0.1, 8.0, 2.0], [1.0, 0.0, 1.0]);
    let rgb = render_rgb(&shot, &scene, 1);
    let focal = 50.0 / 36.0 * 200.0;
    let (px, py) = ((100.0 + x * focal / 18.0) as usize, (100.0 - y * focal / 18.0) as usize);
    rgb[3 * (py * 200 + px)]
}

fn assert_wall_shades_everything_behind_it(lamp: &str) {
    let lit = floor_at(lamp, 0.7, 0.0);
    let dark = floor_at(lamp, 3.0, 0.0);
    assert!(lit > dark + 40, "before the wall {lit}, behind it {dark}");
    // Well to the side: the wall reaches behind the lamp, as that part of the map sees it.
    for y in [-4.5, 4.5] {
        assert_eq!(floor_at(lamp, 3.0, y), dark, "light leaks past the wall at y = {y}");
    }
}

#[test]
fn point_lamp_shadow_holds_for_a_wall_reaching_behind_the_lamp() {
    assert_wall_shades_everything_behind_it(r#"{"type": "point", "pos": [0, 0, 1.5], "energy": 600, "shadow": true}"#);
}

#[test]
fn spot_shadow_holds_for_a_wall_reaching_behind_the_lamp() {
    assert_wall_shades_everything_behind_it(r#"{"type": "spot", "pos": [0, 0, 1.5], "energy": 600, "dir": [0.5, 1, -0.5], "angle": 150}"#);
}
