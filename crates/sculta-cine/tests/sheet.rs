#![allow(clippy::unwrap_used, reason = "test helpers outside #[test] functions unwrap too")]

use sculta_cine::sheet::{pick_frames, unused_cameras, Sheet};
use sculta_cine::shot::Shot;
use sculta_cine::{frame_path, ps1, render_frames, render_sheet, Scene};
use std::path::{Path, PathBuf};

fn shot(frames: &str, cameras: &[i32], extra: &str) -> Shot {
    let cameras: Vec<String> = cameras
        .iter()
        .map(|start| format!(r#"{{"start": {start}, "lens": 50, "eye": [10, {}, 2], "target": [0, 0, 0]}}"#, start % 7))
        .collect();
    let text = format!(
        r#"{{"width": 96, "height": 64, "frames": {frames}, "models": [], "background": [0.2, 0.3, 0.5],
          "groups": {{"mover": {{"rot": [[1, [0, 0, 0]], [40, [0, 0, 90]]]}}}},
          "cameras": [{}],
          "lights": [{{"type": "sun", "dir": [-1, 0.4, -0.6], "energy": 3}}]{extra}}}"#,
        cameras.join(",")
    );
    let shot = ps1::parse(&text, false).unwrap();
    shot.validate().unwrap();
    shot
}

fn scene() -> Scene {
    let mut scene = Scene::new();
    scene.add_mesh("cube", Some("mover".into()), &sculta_core::primitives::make_box(2.0, 2.0, 2.0, 0));
    scene
}

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sculta-sheet-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn read(path: &Path) -> Picture {
    let mut reader = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap())).read_info().unwrap();
    let mut rgb = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgb).unwrap();
    rgb.truncate(info.buffer_size());
    (info.width as usize, info.height as usize, rgb)
}

/// The pixels of the `i`th picture on the sheet.
fn cell(sheet: &Sheet, png: &Picture, i: usize) -> Vec<u8> {
    assert_eq!([png.0, png.1], sheet.size);
    let ([x, y], [w, h]) = (sheet.corner(i), sheet.picture);
    (y..y + h).flat_map(|row| png.2[3 * (row * png.0 + x)..][..3 * w].iter().copied()).collect()
}

/// Width, height and pixels.
type Picture = (usize, usize, Vec<u8>);

/// Render `frames` with `render_frames`, then again onto a sheet; give back both.
fn both(name: &str, shot: &Shot, frames: &[i32], cell_width: usize) -> (Vec<Picture>, Sheet, Picture) {
    let (dir, scene) = (tmp(name), scene());
    let pattern = dir.join("f_%04d.png").to_string_lossy().into_owned();
    render_frames(shot, &scene, frames, &pattern, 1, &|_, _| {}).unwrap();
    let written = frames.iter().map(|&f| read(&frame_path(&pattern, f))).collect();
    let sheet = Sheet::new(shot, frames, cell_width, None, 2).unwrap();
    let path = dir.join("sheet.png");
    render_sheet(shot, &scene, &sheet, frames, &path, None, 3, &|_, _| {}).unwrap();
    let png = read(&path);
    std::fs::remove_dir_all(&dir).unwrap();
    (written, sheet, png)
}

#[test]
fn two_frames_of_every_camera_at_35_and_85_percent() {
    // Cameras on for frames 1..=100, 101..=120 and 121..=200; listed out of order.
    let s = shot("[1, 200]", &[121, 1, 101], "");
    assert_eq!(pick_frames(&s, 2), [36, 86, 108, 118, 149, 189]);
    assert_eq!(pick_frames(&s, 1), [71, 115, 177]);
    assert!(unused_cameras(&s).is_empty());
    // Only the frames of the shot count; the first cut covers those before its start.
    let s = shot("[11, 30]", &[20, 5, 25, 90], "");
    assert_eq!(pick_frames(&s, 2), [14, 18, 21, 24, 27, 30]);
    assert_eq!(unused_cameras(&s), [4]);
    // A camera on for one frame is pictured once.
    assert_eq!(pick_frames(&shot("[1, 3]", &[1, 2, 3], ""), 2), [1, 2, 3]);
    let s = shot("[1, 100]", &[30], "");
    assert_eq!(pick_frames(&s, 4), [18, 43, 68, 93], "one camera covers the whole range");
}

#[test]
fn pictures_are_the_frames_that_would_be_written() {
    let styles = [("plain", r#", "samples": 4"#), ("ps1", r#", "style": "ps1", "ps1": {"upscale": 1}"#)];
    for (name, extra) in styles {
        let s = shot("[1, 40]", &[1, 20], extra);
        let frames = pick_frames(&s, 2);
        let (written, sheet, png) = both(name, &s, &frames, 270);
        assert_eq!(sheet.picture, [96, 64], "frames are never enlarged");
        for (i, frame) in written.iter().enumerate() {
            assert!(cell(&sheet, &png, i) == frame.2, "{name}: picture {i}, frame {}", frames[i]);
        }
        assert!(written[0].2 != written[1].2, "the frames differ, so the order matters");
    }
}

#[test]
fn ps1_pictures_keep_square_pixels() {
    // 48x32 rendered, enlarged 4x to 192x128.
    let s = shot("[1, 40]", &[1], r#", "style": "ps1", "ps1": {"upscale": 4, "resolution": [48, 32]}"#);
    // (asked, kept every): 4 gives back the rendered pixels; 3 would not divide
    // them evenly, so 4 again; 2 halves each; 5 skips to every second one.
    for (asked, k) in [(48, 4), (64, 4), (96, 2), (40, 8), (500, 1)] {
        let (written, sheet, png) = both(&format!("square-{asked}"), &s, &[7], asked);
        let [w, h] = [192 / k, 128 / k];
        assert_eq!(sheet.picture, [w, h], "asked {asked}");
        let full = &written[0].2;
        let want: Vec<u8> = (0..h).flat_map(|y| (0..w).flat_map(move |x| full[3 * ((y * k + k / 2) * 192 + x * k + k / 2)..][..3].to_vec())).collect();
        assert!(cell(&sheet, &png, 0) == want, "asked {asked}");
    }
}

#[test]
fn other_pictures_are_averaged_down() {
    let s = shot("[1, 40]", &[1], "");
    let (written, sheet, png) = both("smooth", &s, &[9], 40);
    assert_eq!(sheet.picture, [40, 27]);
    let full = image::RgbImage::from_raw(96, 64, written[0].2.clone()).unwrap();
    assert!(cell(&sheet, &png, 0) == image::imageops::thumbnail(&full, 40, 27).into_raw());
}

#[test]
fn a_frame_may_appear_twice_and_columns_can_be_set() {
    let s = shot("[1, 40]", &[1], "");
    let sheet = Sheet::new(&s, &[5, 8, 5], 96, Some(2), 1).unwrap();
    assert_eq!((sheet.cols, sheet.size[0]), (2, 96 * 2 + 4));
    let dir = tmp("twice");
    let path = dir.join("sheet.png");
    render_sheet(&s, &scene(), &sheet, &[5, 8], &path, None, 1, &|_, _| {}).unwrap();
    let png = read(&path);
    assert!(cell(&sheet, &png, 0) == cell(&sheet, &png, 2));
    assert!(cell(&sheet, &png, 0) != cell(&sheet, &png, 1));
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(Sheet::new(&s, &[5, 8], 96, Some(9), 1).unwrap().cols, 2);
}

#[test]
fn bad_requests_are_refused() {
    let s = shot("[1, 40]", &[1], "");
    let why = |r: Result<Sheet, String>| r.err().unwrap();
    assert_eq!(why(Sheet::new(&s, &[1, 41], 270, None, 2)), "sheet: frame 41 is outside the shot's frames 1..40");
    assert!(why(Sheet::new(&s, &[0], 270, None, 2)).contains("frame 0 is outside"));
    assert!(why(Sheet::new(&s, &[], 270, None, 2)).contains("no frames"));
    assert!(why(Sheet::new(&s, &[1], 8, None, 2)).contains("32..=8192"));
    // 20000 pictures of 96x64 are far over the limit.
    let many = vec![1; 20_000];
    assert!(why(Sheet::new(&s, &many, 270, None, 1)).contains("over the limit"));
    assert!(why(Sheet::new(&s, &many, 270, Some(1), 1)).contains("over the limit"));
}
