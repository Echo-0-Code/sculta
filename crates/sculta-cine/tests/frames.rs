use sculta_cine::{frame_path, render_rgb, shot::Shot, Scene};

fn shot(json: &str) -> Shot {
    let s: Shot = serde_json::from_str(json).expect("shot parses");
    s.validate().expect("shot is valid");
    s
}

fn cube_scene() -> Scene {
    let mut scene = Scene::new();
    let mesh = sculta_core::primitives::make_box(2.0, 2.0, 2.0, 0);
    scene.add_mesh("cube", Some("mover".into()), &mesh);
    scene
}

const SHOT: &str = r#"{
  "width": 64, "height": 48, "frames": [1, 10],
  "models": [],
  "groups": {"mover": {"loc": [[1, [0, 0, 0]], [10, [0, 0, 100]]]}},
  "cameras": [{"start": 1, "lens": 50, "eye": [10, 0, 0], "target": [0, 0, 0]}],
  "lights": [{"type": "sun", "dir": [-1, 0.2, -0.3], "energy": 3}]
}"#;

#[test]
fn keyed_group_moves_part_out_of_view() {
    let s = shot(SHOT);
    let scene = cube_scene();
    let centre = |rgb: &[u8]| {
        let i = 3 * (24 * 64 + 32);
        [rgb[i], rgb[i + 1], rgb[i + 2]]
    };
    let first = render_rgb(&s, &scene, 1);
    let last = render_rgb(&s, &scene, 10);
    assert_ne!(centre(&first), [0, 0, 0], "cube covers the centre at frame 1");
    assert_eq!(centre(&last), [0, 0, 0], "cube has flown out of view by frame 10");
}

#[test]
fn camera_cuts_switch_at_their_start_frame() {
    let s = shot(&SHOT.replace(
        r#"[{"start": 1,"#,
        r#"[{"start": 5, "lens": 50, "eye": [-10, 0, 0], "target": [-20, 0, 0]}, {"start": 1,"#,
    ));
    assert_eq!(s.camera_at(4).start, 1);
    assert_eq!(s.camera_at(5).start, 5);
    let scene = Scene::new();
    assert_eq!(render_rgb(&s, &scene, 5).len(), 64 * 48 * 3);
}

#[test]
fn frame_patterns_expand() {
    assert_eq!(frame_path("f_%04d.png", 7).to_string_lossy(), "f_0007.png");
    assert_eq!(frame_path("f_####.png", 12).to_string_lossy(), "f_0012.png");
    assert_eq!(frame_path("still.png", 3).to_string_lossy(), "still.png");
}

#[test]
fn mip_chain_samples_texels_and_averages() {
    use sculta_cine::{sky::Image, tex::Mipped};
    // 2x2: left column red, right column blue (rows top-down).
    let px = vec![[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    let m = Mipped::new(Image { w: 2, h: 2, px });
    let left = m.sample([0.25, 0.5], 0.0);
    let right = m.sample([0.75, 0.5], 0.0);
    assert!(left[0] > 0.99 && left[2] < 0.01, "{left:?}");
    assert!(right[2] > 0.99 && right[0] < 0.01, "{right:?}");
    let avg = m.sample([0.25, 0.5], 1.0);
    assert!((avg[0] - 0.5).abs() < 1e-3 && (avg[2] - 0.5).abs() < 1e-3, "{avg:?}");
}

#[test]
fn agx_maps_black_to_black_and_compresses_highlights() {
    let black = sculta_cine::post::agx([0.0; 3], false);
    assert!(black.iter().all(|&c| c < 0.01), "{black:?}");
    let hot = sculta_cine::post::agx([50.0; 3], false);
    assert!(hot.iter().all(|&c| c <= 1.05 && c > 0.8), "{hot:?}");
    let mid = sculta_cine::post::agx([0.18; 3], false);
    assert!(mid[0] > 0.05 && mid[0] < 0.5, "{mid:?}");
}

#[test]
fn faded_translucent_part_blends_over_the_background() {
    // A cube with a material that fades out along X: blended, so the pixel lies
    // between the background and the emissive colour.
    let mut scene = Scene::new();
    let mut mesh = sculta_core::primitives::make_box(2.0, 2.0, 2.0, 0);
    mesh.materials = vec![sculta_core::mesh::Material {
        name: "glow".into(),
        color: [0.0, 0.0, 0.0, 1.0],
        emissive: [1.0, 1.0, 1.0],
        double_sided: true,
        ..Default::default()
    }];
    scene.add_mesh("cube", None, &mesh);
    scene.mats[0].fade = Some(sculta_cine::shot::Fade { axis: "x".into(), from: [0.0, 0.5], to: [1.0, 0.5] });
    let s = shot(r#"{
      "width": 32, "height": 32, "frames": [1, 1], "models": [], "samples": 4,
      "cameras": [{"start": 1, "lens": 50, "eye": [10, 0, 0], "target": [0, 0, 0]}]
    }"#);
    let rgb = render_rgb(&s, &scene, 1);
    let c = rgb[3 * (16 * 32 + 16)];
    assert!(c > 60 && c < 250, "half-transparent white over black, got {c}");
}
