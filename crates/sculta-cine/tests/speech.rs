use sculta_cine::{load_scene, render_rgb, shot::Shot, skin, speech, Renderer, Scene};
use std::path::{Path, PathBuf};

/// A folder with the talker, a one-second line (open, wide, shut) and its sound.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sculta_speech_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp folder");
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/talker.glb"), dir.join("talker.glb")).expect("model");
    let frames: Vec<String> = (0..50).map(|i| ["[1,0,0,0]", "[0,1,0,0]", "[0,0,0,1]"][(i / 17).min(2)].to_string()).collect();
    std::fs::write(dir.join("a.mouth.json"), format!(r#"{{"version":1,"fps":50,"frames":[{}]}}"#, frames.join(","))).expect("track");
    wav(&dir.join("a.wav"), 1000, &[8000; 1000]);
    dir
}

fn wav(path: &Path, rate: u32, x: &[i16]) {
    let mut b: Vec<u8> = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
    b.extend(16u32.to_le_bytes());
    b.extend([1u16, 1].iter().flat_map(|v| v.to_le_bytes()));
    b.extend([rate, rate * 2].iter().flat_map(|v| v.to_le_bytes()));
    b.extend([2u16, 16].iter().flat_map(|v| v.to_le_bytes()));
    b.extend(b"data");
    b.extend((x.len() as u32 * 2).to_le_bytes());
    b.extend(x.iter().flat_map(|v| v.to_le_bytes()));
    std::fs::write(path, b).expect("wav");
}

fn shot(speech: &str) -> Shot {
    let s: Shot = serde_json::from_str(&format!(
        r#"{{"width": 96, "height": 96, "fps": 25, "frames": [1, 50],
          "groups": {{"guard": {{}}, "thief": {{"loc": [0.5, 0, 0]}}}},
          "models": [{{"glb": "talker.glb", "group": "guard"}}, {{"glb": "talker.glb", "group": "thief"}}],
          "cameras": [{{"start": 1, "lens": 50, "eye": [0, 1.2, 0.2], "target": [0, 0, 0.17]}}],
          "world": {{"ambient": [0.8, 0.8, 0.8]}}, "speech": [{speech}]}}"#
    ))
    .expect("shot parses");
    s.validate().expect("shot is valid");
    s
}

/// Size of a part's bounds.
fn size(scene: &Scene, group: &str, name: &str) -> [f32; 3] {
    let p = scene.parts.iter().find(|p| p.name == name && p.group.as_deref() == Some(group)).expect("part");
    [0, 1, 2].map(|k| p.hi[k] - p.lo[k])
}

#[test]
fn a_line_shapes_the_mouth_of_the_one_who_says_it() {
    let dir = folder("mouth");
    let s = shot(r#"{"track": "a.mouth.json", "start": 10, "group": "guard"}"#);
    let mut scene = load_scene(&s, &dir).expect("the talker loads");
    let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-3);
    let rest = [0.06, 0.02, 0.01];
    // The line starts on frame 10: "ah", then "ee", then shut lips, then rest again.
    for (f, want) in [(5.0, rest), (13.0, [0.054, 0.02, 0.03]), (22.0, [0.078, 0.02, 0.015]), (30.0, [0.063, 0.02, 0.005]), (48.0, rest)] {
        skin::pose(&mut scene, 25.0, f);
        assert!(near(size(&scene, "guard", "mouth"), want), "frame {f}: {:?}", size(&scene, "guard", "mouth"));
        assert!(near(size(&scene, "thief", "mouth"), rest), "the thief says nothing");
    }
    assert_ne!(render_rgb(&s, &scene, 5), render_rgb(&s, &scene, 13), "it shows");
    assert_eq!(render_rgb(&s, &scene, 5), render_rgb(&s, &scene, 48));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_jaw_drops_at_the_front() {
    let dir = folder("jaw");
    let s = shot(r#"{"track": "a.mouth.json", "group": "guard", "jaw": {"open": 30}}"#);
    let mut scene = load_scene(&s, &dir).expect("the talker loads");
    let jaw = |scene: &Scene| scene.parts.iter().find(|p| p.name == "jaw" && p.group.as_deref() == Some("guard")).map(|p| (p.lo, p.hi)).expect("jaw");
    skin::pose(&mut scene, 25.0, 45.0);
    let shut = jaw(&scene);
    skin::pose(&mut scene, 25.0, 4.0);
    let open = jaw(&scene);
    // 30 degrees on an 0.18 long jaw takes its front down by 0.09; the hinge edge (z 0.1) stays.
    assert!((shut.0[2] - open.0[2] - 0.0846).abs() < 0.002, "{shut:?} {open:?}");
    assert!((open.1[2] - 0.1).abs() < 1e-3, "{open:?}");
    // The front corner is still the lowest: it swung down, not the back.
    let p = scene.parts.iter().find(|p| p.name == "jaw" && p.group.as_deref() == Some("guard")).expect("jaw");
    let lowest = p.pos.iter().min_by(|a, b| a[2].total_cmp(&b[2])).expect("corner");
    assert!(lowest[1] > 0.0, "{lowest:?}");
    std::fs::remove_dir_all(dir).ok();
}

/// A shot of `face.glb`, playing its clip unless `clip` is false, saying `speech`.
fn face(dir: &Path, clip: bool, speech: &str) -> Result<Scene, String> {
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/face.glb"), dir.join("face.glb")).expect("model");
    let clip = if clip { r#", "clip": {"name": "act"}"# } else { "" };
    let s: Shot = serde_json::from_str(&format!(
        r#"{{"width": 32, "height": 32, "fps": 25, "frames": [1, 50], "groups": {{"g": {{}}}}, "models": [{{"glb": "face.glb", "group": "g"{clip}}}],
          "cameras": [{{"start": 1, "lens": 50, "eye": [0, -9, 0], "target": [0, 0, 0]}}], "speech": [{speech}]}}"#
    ))
    .expect("shot parses");
    s.validate()?;
    load_scene(&s, dir)
}

#[test]
fn a_face_with_shapes_speaks_with_them() {
    let dir = folder("shapes");
    let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-3);
    // "ah" makes the head three times as tall and "ee" twice as wide; the clip holds a quarter of
    // a grin (a quarter deeper) throughout. The `mouth` part is not stretched as well.
    for (clip, deep) in [(true, 1.25), (false, 1.0)] {
        let mut scene = face(&dir, clip, r#"{"track": "a.mouth.json", "start": 10}"#).expect("loads");
        for (f, want) in [(5.0, [1.0, deep, 1.0]), (13.0, [1.0, deep, 3.0]), (22.0, [2.0, deep, 1.0]), (30.0, [1.0, deep, 1.0])] {
            skin::pose(&mut scene, 25.0, f);
            assert!(near(size(&scene, "g", "head"), want), "frame {f}: {:?}", size(&scene, "g", "head"));
            assert!(near(size(&scene, "g", "mouth"), [0.4, 0.1, 0.1]), "frame {f}: {:?}", size(&scene, "g", "mouth"));
        }
    }
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn sounds_can_drive_shapes_by_any_name() {
    let dir = folder("names");
    // "ah" drives two shapes at once; the clip's own quarter of a grin gives way to the louder one.
    let mut scene = face(&dir, true, r#"{"track": "a.mouth.json", "shapes": {"aa": ["aa", "grin"], "ee": "grin"}}"#).expect("loads");
    skin::pose(&mut scene, 25.0, 4.0);
    assert_eq!(size(&scene, "g", "head").map(|v| v.round()), [1.0, 2.0, 3.0]);
    skin::pose(&mut scene, 25.0, 13.0);
    assert_eq!(size(&scene, "g", "head").map(|v| v.round()), [1.0, 2.0, 1.0], "`ee` was given to the grin");
    skin::pose(&mut scene, 25.0, 45.0);
    assert!((size(&scene, "g", "head")[1] - 1.25).abs() < 1e-3, "the acted grin is back");
    let e = face(&dir, true, r#"{"track": "a.mouth.json", "shapes": {"oo": "pucker"}}"#).err().expect("fails");
    assert!(e.contains("`pucker`") && e.contains("grin"), "{e}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_shaped_face_notices_a_new_take() {
    let dir = folder("shape_keys");
    let shot = r#"{"width": 32, "height": 32, "frames": [1, 50], "models": [{"glb": "face.glb"}], "cameras": [{"start": 1, "lens": 50, "eye": [0, -9, 0], "target": [0, 0, 0]}], "speech": [{"track": "a.mouth.json"}]}"#;
    let s: Shot = serde_json::from_str(shot).expect("parses");
    face(&dir, false, r#"{"track": "a.mouth.json"}"#).expect("copies the model");
    let key = || Renderer::bare(&s, &load_scene(&s, &dir).expect("loads")).frame_key(5);
    let before = key();
    assert_eq!(before, key());
    std::fs::write(dir.join("a.mouth.json"), r#"{"version":1,"fps":50,"frames":[[0,0,1,0]]}"#).expect("track");
    assert_ne!(before, key());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn changed_frames_notice_a_new_take() {
    let dir = folder("keys");
    let s = shot(r#"{"track": "a.mouth.json", "group": "guard"}"#);
    let key = |s: &Shot| Renderer::bare(s, &load_scene(s, &dir).expect("loads")).frame_key(5);
    let before = key(&s);
    assert_eq!(before, key(&s));
    assert_ne!(before, key(&shot(r#"{"track": "a.mouth.json", "group": "guard", "start": 3}"#)));
    std::fs::write(dir.join("a.mouth.json"), r#"{"version":1,"fps":50,"frames":[[0,0,1,0]]}"#).expect("track");
    assert_ne!(before, key(&s), "the track's contents count");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn lines_are_mixed_where_they_are_said() {
    let dir = folder("mix");
    let s = shot(r#"{"track": "a.mouth.json", "start": 11, "group": "guard"}, {"track": "a.mouth.json", "start": 36, "group": "thief"}"#);
    let out = dir.join("mix.wav");
    let secs = speech::write_audio(&s, &dir, 1, 50, &out).expect("mixes");
    assert!((secs - 2.0).abs() < 1e-6, "{secs}");
    let x: Vec<i16> = std::fs::read(&out).expect("mix")[44..].chunks_exact(2).map(|v| i16::from_le_bytes([v[0], v[1]])).collect();
    // 25 frames a second at 1000 Hz: 40 samples a frame. The second line is cut at the shot's end.
    assert_eq!((x.len(), x[399], x[1399], x[1999]), (2000, 0, 8000, 8000));
    assert!((x[400] - 8000).abs() <= 1, "{}", x[400]);
    // From frame 21 on, the first line is already under way.
    speech::write_audio(&s, &dir, 21, 50, &out).expect("mixes");
    let x = std::fs::read(&out).expect("mix");
    assert_ne!(x[44..46], [0, 0]);
    wav(&dir.join("other.wav"), 2000, &[1; 10]);
    let odd = shot(r#"{"track": "a.mouth.json"}, {"track": "a.mouth.json", "sound": "other.wav"}"#);
    assert!(speech::write_audio(&odd, &dir, 1, 50, &out).expect_err("rates differ").contains("2000 Hz"));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn mistakes_are_named() {
    let dir = folder("bad");
    let fails = |speech: &str| load_scene(&shot(speech), &dir).err().expect("fails");
    assert!(fails(r#"{"track": "none.mouth.json"}"#).contains("none.mouth.json"));
    let e = fails(r#"{"track": "a.mouth.json", "mouth": "lips", "jaw": {"part": "chin"}, "group": "thief"}"#);
    assert!(e.contains("`lips`") && e.contains("`chin`") && e.contains("`thief`"), "{e}");
    let s: Shot = serde_json::from_str(r#"{"width": 8, "height": 8, "frames": [1, 1], "models": [], "cameras": [], "speech": [{"track": "a", "group": "nobody"}]}"#).expect("parses");
    assert!(s.validate().expect_err("unknown group").contains("nobody"));
    std::fs::remove_dir_all(dir).ok();
}
