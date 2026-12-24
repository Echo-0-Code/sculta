//! `retarget`: a clip of one skeleton on another.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::string_add, reason = "tests")]

use sculta_core::math::Vec3;
use sculta_core::retarget::RetargetOptions;
use sculta_core::Scene;
use sculta_lang::{eval_script_typed, Dialect};

/// A figure with legs of length 2 * `leg`, its feet `wide` from the middle, named as Rigify does
/// or as Godot does. Each foot and the right hand carry a small box to measure by.
fn figure(leg: f64, wide: f64, rigify: bool) -> String {
    let names = if rigify {
        ["spine", "spine.001", "thigh.", "shin.", "foot.", "toe.", "upper_arm.R", "forearm.R", "hand.R"]
    } else {
        ["Hips", "Spine", "UpperLeg", "LowerLeg", "Foot", "Toes", "RightUpperArm", "RightLowerArm", "RightHand"]
    };
    let [hips, spine, thigh, shin, foot, toe, upper, lower, hand] = names;
    let side = |base: &str, right: bool| match (rigify, right) {
        (true, _) => format!("{base}{}", if right { "R" } else { "L" }),
        (false, _) => format!("{}{base}", if right { "Right" } else { "Left" }),
    };
    let top = 0.1 + 2.0 * leg;
    // Thighs and shins divide the leg in another way.
    let knee = top - leg * if rigify { 1.0 } else { 1.25 };
    let mut out = format!("bone(\"{hips}\", \"\", (0, 0, {top}), (0, 0, {}))\n", top + 0.2);
    out += &format!("bone(\"{spine}\", \"{hips}\", (0, 0, {}), (0, 0, {}))\n", top + 0.2, top + 0.6);
    for right in [false, true] {
        let x = if right { -wide } else { wide };
        let n = |base: &str| side(base, right);
        out += &format!("bone(\"{}\", \"{hips}\", ({x}, 0, {top}), ({x}, -0.02, {}))\n", n(thigh), knee);
        out += &format!("bone(\"{}\", \"{}\", ({x}, -0.02, {}), ({x}, 0, 0.1))\n", n(shin), n(thigh), knee);
        out += &format!("bone(\"{}\", \"{}\", ({x}, 0, 0.1), ({x}, -0.2, 0.02))\n", n(foot), n(shin));
        out += &format!("bone(\"{}\", \"{}\", ({x}, -0.2, 0.02), ({x}, -0.3, 0.02))\n", n(toe), n(foot));
        out += &format!("sole{} = box(0.05, 0.2, 0.05, at=({x}, -0.1, 0.03))\nbind(\"sole{}\", \"{}\")\n", u8::from(right), u8::from(right), n(foot));
    }
    let z = top + 0.5;
    out += &format!("bone(\"{upper}\", \"{spine}\", (-0.2, 0, {z}), (-0.5, 0.02, {z}))\n");
    out += &format!("bone(\"{lower}\", \"{upper}\", (-0.5, 0.02, {z}), (-0.8, 0, {z}))\n");
    out += &format!("bone(\"{hand}\", \"{lower}\", (-0.8, 0, {z}), (-0.9, 0, {z}))\n");
    out += &format!("palm = box(0.02, 0.02, 0.02, at=(-0.8, 0, {z}))\nbind(\"palm\", \"{hand}\")\n");
    out
}

fn eval(asset: Option<&[u8]>, src: &str) -> Result<Scene, String> {
    let mut scene = Scene::new();
    if let Some(glb) = asset {
        scene.insert_asset("walk.glb".to_string(), glb.to_vec());
    }
    eval_script_typed(&mut scene, Dialect::Pipe, src).map_err(|e| e.to_string())?;
    Ok(scene)
}

/// The tall figure walks 0.6 forward over its left foot, which stays down, and lifts the right.
fn walk() -> Vec<u8> {
    let mut src = figure(0.9, 0.15, true);
    for i in 0..=12 {
        let f = f64::from(i) / 12.0;
        let (time, y) = (f, 0.3 - 0.6 * f);
        src += &format!("key(\"walk\", {time}, \"spine\", (0, 0, 0, 0, {y}, -0.12))\n");
        src += &format!("reach_key(\"walk\", {time}, \"shin.L\", (0.15, 0, 0.1), bend=(0, -1, 0))\n");
        src += &format!("reach_key(\"walk\", {time}, \"shin.R\", (-0.15, {}, {}), bend=(0, -1, 0))\n", 0.5 - 1.0 * f, 0.1 + 0.3 * f * (1.0 - f));
        src += &format!("key(\"walk\", {time}, \"upper_arm.R\", (0, {}, 0))\n", 40.0 * f);
    }
    let mut scene = eval(None, &src).unwrap();
    // The legs swing about x alone, so turning the feet back by as much keeps them flat.
    for side in ["L", "R"] {
        let tracks = &mut scene.rig.anims.get_mut("walk").unwrap().tracks;
        let (thigh, shin) = (tracks[&format!("thigh.{side}")].clone(), tracks[&format!("shin.{side}")].clone());
        let flat = thigh.iter().zip(&shin).map(|(a, b)| vec![a[0], -a[1] - b[1], 0.0, 0.0]).collect();
        tracks.insert(format!("foot.{side}"), flat);
    }
    scene.export_rigged_glb(&scene.rig).unwrap().bytes
}

fn centre(scene: &Scene, part: &str, clip: &str, time: f64) -> Vec3 {
    let pose = scene.rig.pose_named(clip, time).unwrap();
    let mut alone = Scene::new();
    alone.set_part(part, (**scene.get_part(part).unwrap()).clone()).unwrap();
    let mut rig = (*scene.rig).clone();
    rig.bind.retain(|bound, _| bound == part);
    let mesh = rig.posed_mesh(&alone, &pose).unwrap().0;
    mesh.verts.iter().fold(Vec3::ZERO, |s, v| s + *v) * (1.0 / mesh.verts.len() as f64)
}

fn channels(glb: &[u8], clip: &str) -> Vec<(String, Vec<u8>)> {
    let len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let json: serde_json::Value = serde_json::from_slice(&glb[20..20 + len]).unwrap();
    let anim = json["animations"].as_array().unwrap().iter().find(|a| a["name"] == clip).unwrap();
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    for c in anim["channels"].as_array().unwrap() {
        let sampler = &anim["samplers"][c["sampler"].as_u64().unwrap() as usize];
        let bone = &json["nodes"][c["target"]["node"].as_u64().unwrap() as usize]["name"];
        for key in ["input", "output"] {
            let acc = &json["accessors"][sampler[key].as_u64().unwrap() as usize];
            let view = &json["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
            let (at, n) = (view["byteOffset"].as_u64().unwrap() as usize, view["byteLength"].as_u64().unwrap() as usize);
            out.push((format!("{bone} {} {key}", c["target"]["path"]), glb[28 + len + at..][..n].to_vec()));
        }
    }
    out.sort();
    out
}

#[test]
fn a_walk_on_much_shorter_legs_keeps_its_foot_down() {
    let glb = walk();
    let place = |extra: &str| {
        let src = figure(0.35, 0.25, false) + &format!("retarget(\"walk\", from=\"walk.glb\"{extra})");
        eval(Some(&glb), &src).unwrap()
    };
    let slide = |scene: &Scene| {
        let first = centre(scene, "sole0", "walk", 0.0);
        (0..=60).map(|i| centre(scene, "sole0", "walk", f64::from(i) / 60.0) - first).map(|d| d.x.hypot(d.y)).fold(0.0, f64::max)
    };
    let mut locked = place("");
    assert!(slide(&locked) < 0.003, "{}", slide(&locked));
    let free = slide(&place(", feet=false"));
    assert!(free > 0.006, "{free}");
    // The figure goes as far as its legs are long, and the slide is reported.
    let hips = |t: f64| locked.rig.pose_named("walk", t).unwrap()["Hips"];
    let gone = hips(0.0)[4] - hips(1.0)[4];
    assert!((gone - 0.6 * 0.35 / 0.9).abs() < 0.01, "{gone}");
    let options = RetargetOptions { name: Some("again".into()), ..RetargetOptions::default() };
    let done = locked.retarget("walk", "walk.glb", &options).unwrap();
    assert!((done.scale - 0.35 / 0.9).abs() < 0.001 && done.slide_mm.unwrap() < 3.0, "{done:?}");
}

#[test]
fn onto_its_own_skeleton_a_clip_comes_back_the_same() {
    let glb = walk();
    let same = eval(Some(&glb), "load_rig(\"walk.glb\")\nretarget(\"walk\", from=\"walk.glb\", name=\"again\")").unwrap();
    let out = same.export_rigged_glb(&same.rig).unwrap().bytes;
    assert_eq!(channels(&glb, "walk"), channels(&out, "again"));
    // One more bone makes it another skeleton, and everything is worked out.
    let src = "load_rig(\"walk.glb\")\nbone(\"Hat\", \"spine.001\", (0, 0, 3), (0, 0, 3.1))\n\
        retarget(\"walk\", from=\"walk.glb\", name=\"again\")";
    let solved = eval(Some(&glb), src).unwrap();
    for part in ["sole0", "sole1", "palm"] {
        for i in 0..=24 {
            let t = f64::from(i) / 24.0;
            let gap = (centre(&solved, part, "walk", t) - centre(&solved, part, "again", t)).len();
            assert!(gap < 2e-4, "{part} at {t}: {gap}");
        }
    }
}

#[test]
fn a_hand_holds_a_marker_and_bones_can_be_named() {
    let glb = walk();
    let src = figure(0.35, 0.25, false)
        + "marker(\"Grip\", at=(-0.5, -0.25, 1.1), bone=\"Hips\")\n\
           retarget(\"walk\", from=\"walk.glb\", hands=[(\"RightHand\", \"Grip\")], map=[(\"Spine\", \"spine.001\")])";
    let scene = eval(Some(&glb), &src).unwrap();
    for t in [0.0, 0.4, 1.0] {
        let hips = scene.rig.pose_named("walk", t).unwrap()["Hips"];
        let turn = Vec3::euler_xyz_deg_matrix(hips[0], hips[1], hips[2]);
        let head = Vec3::new(0.0, 0.0, 0.8);
        let grip = (Vec3::new(-0.5, -0.25, 1.1) - head).mul_mat3(&turn) + head + Vec3::new(hips[3], hips[4], hips[5]);
        assert!((centre(&scene, "palm", "walk", t) - grip).len() < 1e-3);
    }
}

#[test]
fn mistakes_are_named() {
    let glb = walk();
    for (line, why) in [
        ("retarget(\"run\", from=\"walk.glb\")", "it has: walk"),
        ("retarget(\"walk\", from=\"walk.glb\", map=[(\"Hips\", \"pelvis\")])", "no bone 'pelvis'"),
        ("retarget(\"walk\", from=\"walk.glb\", map=\"Hips\")", "list of pairs"),
        ("retarget(\"walk\", from=\"walk.glb\", hands=[(\"RightHand\", \"Cup\")])", "no marker is called 'Cup'"),
        ("key(\"walk\", 0, \"Hips\", (0, 0, 0))\nretarget(\"walk\", from=\"walk.glb\")", "another name"),
    ] {
        let error = eval(Some(&glb), &(figure(0.35, 0.25, false) + line)).err().unwrap();
        assert!(error.contains(why), "{error}");
    }
}
