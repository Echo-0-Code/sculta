use sculta_cine::{render_rgb, shot::Shot, Scene};
use sculta_core::primitives::make_box;

/// A white half-see-through plate, face on, filling the middle of the frame.
/// Its front face is two triangles whose shared diagonal runs through pixel centres.
#[test]
fn shared_edges_of_translucent_triangles_blend_once() {
    let shot: Shot = serde_json::from_str(
        r#"{"width": 120, "height": 120, "frames": [1, 1], "background": [0, 0, 0], "models": [],
          "cameras": [{"start": 1, "lens": 50, "eye": [0, -5, 0], "target": [0, 0, 0]}],
          "world": {"ambient": [1, 1, 1]}}"#,
    )
    .expect("shot parses");
    let mut scene = Scene::new();
    scene.add_mesh("glass", None, &make_box(2.0, 0.02, 2.0, 0));
    scene.mats[0].alpha = 0.5;
    let rgb = render_rgb(&shot, &scene, 1);
    let at = |x: usize, y: usize| rgb[3 * (y * 120 + x)];
    let centre = at(60, 45);
    assert!(centre > 100, "the plate is in view");
    // Both faces of the plate cover all of this square, so every pixel blends the same layers.
    for y in 35..85 {
        for x in 35..85 {
            assert_eq!(at(x, y), centre, "pixel ({x}, {y})");
        }
    }
}
