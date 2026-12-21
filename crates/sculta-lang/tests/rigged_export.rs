//! `eval --rigged`: the skinned `.glb`, and the promise that the ordinary export does not change.

#![allow(clippy::unwrap_used, reason = "test helpers outside #[test] functions unwrap too")]

use sculta_core::Scene;
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::Value;

const PARTS: &str = r#"
base = box(1, 1, 0.2, at=(0, 0, -0.1)) | mat("stone", color=(0.5, 0.5, 0.5))
arm = box(0.2, 0.2, 2.0, at=(0, 0, 1.0)) | mat("iron", color=(0.3, 0.3, 0.3))
tip = box(0.3, 0.3, 0.3, at=(0, 0, 2.15)) | pivot("base")
"#;

const RIG: &str = r#"
bone("Root", "", (0, 0, 0), (0, 0, 1))
bone("Upper", "Root", (0, 0, 1), (0, 0, 2))
bind("arm", ["Root", "Upper"])
bind("tip", "Upper")
spring("Upper", "Upper", stiffness=2.0)
key("bend", 0.0, "Upper", (0, 0, 0))
key("bend", 1.0, "Upper", (90, 0, 0, 0, 0, 0.5))
"#;

fn scene(src: &str) -> Scene {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, src).expect("script evaluates");
    scene
}

fn chunks(glb: &[u8]) -> (Value, &[u8]) {
    let len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    assert_eq!(u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize, glb.len());
    (serde_json::from_slice(&glb[20..20 + len]).unwrap(), &glb[28 + len..])
}

fn floats(json: &Value, bin: &[u8], accessor: &Value, per: usize) -> Vec<Vec<f32>> {
    let acc = &json["accessors"][accessor.as_u64().unwrap() as usize];
    let view = &json["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize];
    let at = view["byteOffset"].as_u64().unwrap() as usize;
    let count = acc["count"].as_u64().unwrap() as usize;
    bin[at..at + count * per * 4]
        .chunks_exact(per * 4)
        .map(|c| c.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect())
        .collect()
}

fn node<'a>(json: &'a Value, name: &str) -> &'a Value {
    json["nodes"].as_array().unwrap().iter().find(|n| n["name"] == name).unwrap()
}

#[test]
fn ordinary_export_is_byte_identical_with_and_without_a_rig() {
    let plain = scene(PARTS).export_scene_glb_bytes(true).unwrap();
    let rigged = scene(&format!("{PARTS}{RIG}")).export_scene_glb_bytes(true).unwrap();
    assert_eq!(plain, rigged);
}

#[test]
fn rigged_export_has_skeleton_weights_and_clips() {
    let scene = scene(&format!("{PARTS}{RIG}"));
    let out = scene.export_rigged_glb(&scene.rig).unwrap();
    assert_eq!((out.bones, out.clips), (2, 1));
    assert_eq!(out.unbound, ["base"]);
    let (json, bin) = chunks(&out.bytes);
    assert_eq!(json["buffers"][0]["byteLength"].as_u64().unwrap() as usize, bin.len());

    // Joints sit at the bone heads, parent-relative, Y-up.
    assert_eq!(node(&json, "Upper")["translation"], serde_json::json!([0.0, 1.0, 0.0]));
    assert_eq!(node(&json, "Root")["children"].as_array().unwrap().len(), 1);
    assert_eq!(json["skins"][0]["joints"].as_array().unwrap().len(), 2);
    assert!(node(&json, "base")["skin"].is_null());
    assert!(node(&json, "tip").get("translation").is_none(), "skinned vertices are in world space");

    for part in ["arm", "tip"] {
        let mesh = node(&json, part)["mesh"].as_u64().unwrap() as usize;
        assert_eq!(node(&json, part)["skin"], 0);
        for prim in json["meshes"][mesh]["primitives"].as_array().unwrap() {
            let weights = floats(&json, bin, &prim["attributes"]["WEIGHTS_0"], 4);
            assert!(weights.iter().all(|w| (w.iter().sum::<f32>() - 1.0).abs() < 1e-5));
            assert!(!prim["attributes"]["JOINTS_0"].is_null());
        }
    }

    let anim = &json["animations"][0];
    assert_eq!(anim["name"], "bend");
    let channels = anim["channels"].as_array().unwrap();
    assert_eq!(channels.len(), 2, "rotation and, because a key has an offset, translation");
    let last = |path: &str, per: usize| {
        let channel = channels.iter().find(|c| c["target"]["path"] == path).unwrap();
        let sampler = &anim["samplers"][channel["sampler"].as_u64().unwrap() as usize];
        floats(&json, bin, &sampler["output"], per).pop().unwrap()
    };
    let half = std::f32::consts::FRAC_1_SQRT_2;
    for (got, want) in last("rotation", 4).iter().zip([half, 0.0, 0.0, half]) {
        assert!((got - want).abs() < 1e-6);
    }
    assert_eq!(last("translation", 3), [0.0, 1.5, 0.0]);
}

#[test]
fn rigged_export_refuses_a_missing_rig_and_bad_names() {
    let plain = scene(PARTS);
    assert!(plain.export_rigged_glb(&plain.rig).err().unwrap().to_string().contains("no rig"));
    let wrong = scene(&format!("{PARTS}bone(\"a\", \"\", (0,0,0), (0,0,1))\nbind(\"nope\", \"a\")"));
    assert!(wrong.export_rigged_glb(&wrong.rig).err().unwrap().to_string().contains("'nope'"));
    let mut bad = Scene::new();
    assert!(eval_script_typed(&mut bad, Dialect::Pipe, "spring(\"x\", \"y\")").is_err());
}

#[test]
fn springs_file_takes_end_length_from_the_end_bone() {
    let mut scene = Scene::new();
    let script = "unit('cm')\n\
                  tail = box(10, 90, 10, at=(0, 45, 0))\n\
                  bone('A', '', (0, 0, 0), (0, 60, 0))\n\
                  bone('B', 'A', (0, 60, 0), (0, 90, 0))\n\
                  bind('tail', ['A', 'B'])\n\
                  spring('A', 'B')\n\
                  spring('A', 'A', end_length=0.02)\n";
    eval_script_typed(&mut scene, Dialect::Pipe, script).expect("script evaluates");
    let path = std::env::temp_dir().join(format!("sculta-springs-{}.glb", std::process::id()));
    scene.export_rigged_glb_path(&scene.rig, &path).expect("rigged export");
    let side = path.with_extension("glb.springs.json");
    let springs: Value = serde_json::from_slice(&std::fs::read(&side).expect("springs file")).expect("json");
    let length = |i: usize| springs[i]["end_length"].as_f64().expect("end_length");
    assert!((length(0) - 0.3).abs() < 1e-9, "{springs}");
    assert!((length(1) - 0.02).abs() < 1e-9, "{springs}");
    // Bones run along Sculta +Y, which is Godot -Z; joints have no rest rotation, so that axis
    // is what springs.gd must aim the extended end along.
    assert_eq!(springs[0]["end_axis"], "-Z", "{springs}");
    assert_eq!(springs[1]["end_axis"], "-Z", "{springs}");
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(side);
}

/// Unit quaternions of one bone's rotation channel, in sample order, with their times.
fn rotation_track(json: &Value, bin: &[u8], clip: &str, bone: &str) -> (Vec<f32>, Vec<[f32; 4]>) {
    let anim = json["animations"].as_array().unwrap().iter().find(|a| a["name"] == clip).unwrap();
    let node_index = json["nodes"].as_array().unwrap().iter().position(|n| n["name"] == bone).unwrap();
    let channel = anim["channels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["target"]["path"] == "rotation" && c["target"]["node"] == node_index)
        .unwrap();
    let sampler = &anim["samplers"][channel["sampler"].as_u64().unwrap() as usize];
    let times = floats(json, bin, &sampler["input"], 1).into_iter().map(|v| v[0]).collect();
    let quats = floats(json, bin, &sampler["output"], 4).into_iter().map(|q| [q[0], q[1], q[2], q[3]]).collect();
    (times, quats)
}

/// Total angle the samples turn through, each step taken the short way as glTF LINEAR does.
fn turned_degrees(quats: &[[f32; 4]]) -> f64 {
    quats
        .windows(2)
        .map(|w| {
            let dot: f32 = w[0].iter().zip(w[1]).map(|(a, b)| a * b).sum();
            2.0 * f64::from(dot.abs().min(1.0)).acos().to_degrees()
        })
        .sum()
}

const PROP: &str = r#"
hub = cyl(0.1, 0.2, axis=y, at=(0, 0, 1))
blade = box(1.0, 0.05, 0.1, at=(0, 0, 1))
bone("Prop", "", (0, 0, 1), (0, 0.3, 1))
bind("hub", "Prop")
bind("blade", "Prop")
"#;

#[test]
fn two_keys_0_to_720_export_two_smooth_revolutions() {
    let scene = scene(&format!("{PROP}key(\"run\", 0, \"Prop\", (0, 0, 0))\nkey(\"run\", 2.4, \"Prop\", (0, 720, 0))\n"));
    let out = scene.export_rigged_glb(&scene.rig).unwrap();
    let (json, bin) = chunks(&out.bytes);
    let (times, quats) = rotation_track(&json, bin, "run", "Prop");
    assert!(times.len() > 60, "sampled between the keys: {}", times.len());
    let turned = turned_degrees(&quats);
    assert!((turned - 720.0).abs() < 1.5, "two full turns, got {turned:.2} degrees");
    // No step is near 180 degrees, so no engine can take the wrong way round.
    for w in quats.windows(2) {
        let dot: f32 = w[0].iter().zip(w[1]).map(|(a, b)| a * b).sum();
        assert!(dot > 0.99, "a step of {:.1} degrees", 2.0 * f64::from(dot.min(1.0)).acos().to_degrees());
    }
}

#[test]
fn spin_writes_two_keys_from_rpm_or_turns() {
    let rpm = scene(&format!("{PROP}spin(\"run\", \"Prop\", axis=y, rpm=600, duration=2.4)\n"));
    let keys = &rpm.rig.anims["run"].tracks["Prop"];
    assert_eq!(keys, &vec![vec![0.0, 0.0, 0.0, 0.0], vec![2.4, 0.0, 8640.0, 0.0]], "600 rpm for 2.4 s is 24 turns");

    let turns = scene(&format!("{PROP}spin(\"run\", \"Prop\", z, turns=-2, duration=1, start=0.5, from=30)\n"));
    assert_eq!(turns.rig.anims["run"].tracks["Prop"], vec![vec![0.5, 0.0, 0.0, 30.0], vec![1.5, 0.0, 0.0, -690.0]]);

    let out = turns.export_rigged_glb(&turns.rig).unwrap();
    let (json, bin) = chunks(&out.bytes);
    let (_, quats) = rotation_track(&json, bin, "run", "Prop");
    let turned = turned_degrees(&quats);
    assert!((turned - 720.0).abs() < 1.5, "{turned}");

    for bad in [
        "spin(\"run\", \"Prop\", y, duration=1)",
        "spin(\"run\", \"Prop\", y, rpm=60, turns=1, duration=1)",
        "spin(\"run\", \"Prop\", w, rpm=60, duration=1)",
        "spin(\"run\", \"Prop\", y, rpm=60, duration=0)",
        "spin(\"run\", \"Nope\", y, rpm=60, duration=1)",
    ] {
        let mut s = Scene::new();
        assert!(eval_script_typed(&mut s, Dialect::Pipe, &format!("{PROP}{bad}\n")).is_err(), "{bad}");
    }
}
