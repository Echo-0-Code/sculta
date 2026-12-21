use sculta_cine::{render_rgb, shot::Shot, view_at, Scene};

fn parse(json: &str) -> Shot {
    serde_json::from_str(json).expect("shot parses")
}

fn shot(json: &str) -> Shot {
    let s = parse(json);
    s.validate().expect("shot is valid");
    s
}

/// A small box at `at`, the camera on +X looking back at the origin (+Y is its right).
fn box_scene() -> Scene {
    let mut scene = Scene::new();
    scene.add_mesh("box", Some("box".into()), &sculta_core::primitives::make_box(1.0, 1.0, 1.0, 0));
    scene
}

fn camera_shot(at: [f32; 3], camera: &str) -> String {
    format!(
        r#"{{
  "width": 96, "height": 64, "frames": [1, 11],
  "models": [],
  "groups": {{"box": {{"loc": [{}, {}, {}]}}}},
  "cameras": [{{"start": 1, "eye": [10, 0, 0], "target": [0, 0, 0], {camera}}}],
  "lights": [{{"type": "sun", "dir": [-1, 0.2, -0.3], "energy": 3}}]
}}"#,
        at[0], at[1], at[2]
    )
}

/// Lit pixel count and their mean position, in pixels from the image centre (y down).
fn coverage(rgb: &[u8], w: usize) -> (usize, f32, f32) {
    let h = rgb.len() / 3 / w;
    let (mut n, mut sx, mut sy) = (0, 0.0, 0.0);
    for y in 0..h {
        for x in 0..w {
            if rgb[3 * (y * w + x)..][..3].iter().any(|&c| c > 0) {
                n += 1;
                sx += x as f32 + 0.5 - 0.5 * w as f32;
                sy += y as f32 + 0.5 - 0.5 * h as f32;
            }
        }
    }
    (n, sx / n.max(1) as f32, sy / n.max(1) as f32)
}

#[test]
fn keyed_lens_zooms_in() {
    let s = shot(&camera_shot([0.0; 3], r#""lens": [[1, 20], [11, 80]]"#));
    let (wide, mid, tele) = (view_at(&s, 1).focal, view_at(&s, 6).focal, view_at(&s, 11).focal);
    assert!((tele / wide - 4.0).abs() < 1e-4, "4x the lens, 4x the focal length: {wide} {tele}");
    assert!((mid / wide - 2.5).abs() < 1e-4, "halfway is 50 mm: {mid}");
    let scene = box_scene();
    let (a, _, _) = coverage(&render_rgb(&s, &scene, 1), 96);
    let (b, _, _) = coverage(&render_rgb(&s, &scene, 11), 96);
    assert!(a > 20 && b > 12 * a, "the box grows about 16x in area: {a} -> {b} pixels");

    let fov = shot(&camera_shot([0.0; 3], r#""fov_y": [[1, 60], [11, 30]]"#));
    let (f1, f11) = (view_at(&fov, 1).focal, view_at(&fov, 11).focal);
    let want = (30f32.to_radians()).tan() / (15f32.to_radians()).tan();
    assert!((f11 / f1 - want).abs() < 1e-4, "{f1} {f11}");
}

#[test]
fn roll_turns_the_picture_clockwise() {
    // The box sits right of the target; rolled 90 degrees it shows below the centre.
    let scene = box_scene();
    let level = render_rgb(&shot(&camera_shot([0.0, 2.0, 0.0], r#""lens": 35"#)), &scene, 1);
    let rolled = render_rgb(&shot(&camera_shot([0.0, 2.0, 0.0], r#""lens": 35, "roll": 90"#)), &scene, 1);
    let ((n0, x0, y0), (n1, x1, y1)) = (coverage(&level, 96), coverage(&rolled, 96));
    assert!(n0 > 20 && n1 > 20, "{n0} {n1}");
    assert!(x0 > 15.0 && y0.abs() < 3.0, "level: right of centre, at {x0:.1}, {y0:.1}");
    assert!(y1 > 15.0 && x1.abs() < 3.0, "rolled: below centre, at {x1:.1}, {y1:.1}");

    // Keyed, the roll turns the camera's up about its view direction.
    let s = shot(&camera_shot([0.0; 3], r#""lens": 35, "roll": [[1, 0], [11, 60]]"#));
    let (a, b) = (view_at(&s, 1), view_at(&s, 6));
    let turned = a.up.iter().zip(&b.up).map(|(p, q)| p * q).sum::<f32>().clamp(-1.0, 1.0).acos().to_degrees();
    assert!((turned - 30.0).abs() < 0.01, "{turned}");
    let along = b.fwd.iter().zip(&b.up).map(|(p, q)| p * q).sum::<f32>();
    assert!(along.abs() < 1e-6 && a.fwd == b.fwd, "the view direction stays put");
}

#[test]
fn lens_keys_must_stay_in_range() {
    for (camera, ok) in [
        (r#""lens": [[1, 20], [11, 0]]"#, false),
        (r#""fov_y": [[1, 40], [11, 180]]"#, false),
        (r#""fov_y": [[1, 40], [11, 170]]"#, true),
        (r#""lens": 50, "fov_y": 40"#, false),
    ] {
        assert_eq!(parse(&camera_shot([0.0; 3], camera)).validate().is_ok(), ok, "{camera}");
    }
}

#[test]
fn empty_keys_are_rejected() {
    for camera in [r#""lens": []"#, r#""fov_y": {"keys": []}"#, r#""lens": 50, "roll": []"#] {
        assert!(serde_json::from_str::<Shot>(&camera_shot([0.0; 3], camera)).is_err(), "{camera}");
    }
}

#[test]
fn backwards_keys_are_rejected() {
    assert!(serde_json::from_str::<Shot>(&camera_shot([0.0; 3], r#""lens": [[11, 80], [1, 20]]"#)).is_err());
    assert!(serde_json::from_str::<Shot>(&camera_shot([0.0; 3], r#""lens": [[1, 20], [11, 80]]"#)).is_ok());
}
