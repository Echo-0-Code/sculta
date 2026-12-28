//! `sculta sprite`: a box on the ground, seen as a game sprite.

use sculta_cine::sprite::{render, Job};

fn alpha(path: &std::path::Path, x: u32, y: u32) -> u8 {
    image::open(path).expect("a PNG").to_rgba8().get_pixel(x, y)[3]
}

#[test]
fn a_box_gives_a_picture_a_mask_and_a_shadow() {
    let dir = std::env::temp_dir().join(format!("sculta-sprite-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a folder");
    let (picture, team, shadow) = (dir.join("box.png"), dir.join("box_t.png"), dir.join("box_s.png"));
    let job = serde_json::json!({
        "width": 96, "height": 96,
        "camera": {"px_per_unit": 32, "elevation": 45, "pixel_aspect": std::f32::consts::SQRT_2, "anchor": [40, 64]},
        "sun": {"dir": [1.0, -0.55, -1.25], "energy": 3.6, "color": [1.0, 0.94, 0.84], "angle": 4},
        "world": {"color": [0.62, 0.74, 0.95], "strength": 0.55},
        "samples": 16,
        "materials": {"team": {"base": [0.5, 0.5, 0.5], "team": true}},
        "objects": [{"material": "team", "matrix": [1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1], "bevel": 0.02,
            "verts": [[-0.5,-0.5,0],[0.5,-0.5,0],[0.5,0.5,0],[-0.5,0.5,0],[-0.5,-0.5,1],[0.5,-0.5,1],[0.5,0.5,1],[-0.5,0.5,1]],
            // One face wound the wrong way round: the renderer puts it right.
            "faces": [[0,1,2,3],[4,5,6,7],[0,1,5,4],[1,2,6,5],[2,3,7,6],[3,0,4,7]]}],
        "picture": picture, "team": team, "shadow": shadow
    });
    let job: Job = serde_json::from_value(job).expect("a job");
    render(&job, 2).expect("renders");
    // The box covers the anchor and reaches up; a corner of the picture stays empty.
    assert_eq!(alpha(&picture, 40, 48), 255);
    assert_eq!(alpha(&picture, 2, 2), 0);
    assert_eq!(alpha(&team, 40, 48), 255);
    // The sun comes from the left, so the shadow falls to the right of the box.
    assert!(alpha(&shadow, 62, 58) > 60, "{}", alpha(&shadow, 62, 58));
    assert!(alpha(&shadow, 10, 58) < 20, "{}", alpha(&shadow, 10, 58));
    std::fs::remove_dir_all(dir).ok();
}
