//! `load_rig`: a skinned file loaded and written again keeps its skeleton, weights and clips.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::needless_range_loop, reason = "tests")]

use sculta_core::Scene;
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn eval(glb: &[u8], src: &str) -> Result<Scene, String> {
    let mut scene = Scene::new();
    scene.insert_asset("hero.glb".to_string(), glb.to_vec());
    eval_script_typed(&mut scene, Dialect::Pipe, src).map_err(|e| e.to_string())?;
    Ok(scene)
}

fn written(scene: &Scene) -> Vec<u8> {
    scene.export_rigged_glb(&scene.rig).unwrap().bytes
}

/// Two bones with turned and scaled rests under a turned, scaled armature; a strip whose two
/// halves meet in one place with different weights; one linear, one step and one cubic channel.
fn hero() -> Vec<u8> {
    let half = std::f64::consts::FRAC_1_SQRT_2;
    let mut bin: Vec<u8> = Vec::new();
    let mut views = Vec::new();
    let mut accessors = Vec::new();
    let mut floats = |values: &[f32], kind: &str, width: usize| {
        views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": values.len() * 4}));
        bin.extend(values.iter().flat_map(|v| v.to_le_bytes()));
        accessors.push(json!({"bufferView": views.len() - 1, "componentType": 5126, "count": values.len() / width, "type": kind}));
        accessors.len() - 1
    };
    let positions =
        floats(&[0., 0., 0., 1., 0., 0., 0., 1., 0., 1., 0., 0., 1., 1., 0., 0., 1., 0.], "VEC3", 3);
    let weights = floats(
        &[1., 0., 0., 0., 0.75, 0.25, 0., 0., 0.5, 0.5, 0., 0., 0.125, 0.875, 0., 0., 0., 1., 0., 0., 0.5, 0.5, 0., 0.],
        "VEC4",
        4,
    );
    let joints = floats(&[0., 1., 0., 0.].repeat(6), "VEC4", 4);
    // Armature: turned 90 degrees about X and half size. Hips: turned 90 about Z at (0, 1, 0).
    // Spine: twice as large, at (0.5, 0, 0) of the hips.
    let binds = floats(&bind_matrices(half), "MAT4", 16);
    let times = floats(&[0.0, 0.3, 1.0], "SCALAR", 1);
    let turn = floats(&[0., 0., 0.70710677, 0.70710677, 0., 0., 0., 1., 0.6, 0., 0., 0.8], "VEC4", 4);
    let step = floats(&[0.5, 0., 0., 0.75, 0., 0., 0.5, 0.25, 0.], "VEC3", 3);
    let cubic = floats(&(0..27).map(|i| i as f32 / 27.0).collect::<Vec<_>>(), "VEC3", 3);
    let json = json!({
        "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}],
        "nodes": [
            {"name": "Rig", "children": [1, 3], "rotation": [half, 0, 0, half], "scale": [0.5, 0.5, 0.5]},
            {"name": "Hips", "children": [2], "translation": [0, 1, 0], "rotation": [0, 0, half, half]},
            {"name": "Spine", "translation": [0.5, 0, 0], "scale": [2, 2, 2]},
            {"name": "body", "mesh": 0, "skin": 0},
        ],
        "meshes": [{"primitives": [{"attributes": {"POSITION": positions, "JOINTS_0": joints, "WEIGHTS_0": weights}}]}],
        "skins": [{"joints": [1, 2], "inverseBindMatrices": binds}],
        "animations": [{"name": "walk", "samplers": [
            {"input": times, "output": turn, "interpolation": "LINEAR"},
            {"input": times, "output": step, "interpolation": "STEP"},
            {"input": times, "output": cubic, "interpolation": "CUBICSPLINE"},
        ], "channels": [
            {"sampler": 0, "target": {"node": 1, "path": "rotation"}},
            {"sampler": 1, "target": {"node": 2, "path": "translation"}},
            {"sampler": 2, "target": {"node": 1, "path": "translation"}},
        ]}],
        "bufferViews": views, "accessors": accessors, "buffers": [{"byteLength": bin.len()}],
    });
    let mut text = serde_json::to_vec(&json).unwrap();
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut glb = b"glTF".to_vec();
    for word in [2, 28 + text.len() + bin.len(), text.len(), 0x4E4F_534A] {
        glb.extend((word as u32).to_le_bytes());
    }
    glb.extend(text);
    glb.extend((bin.len() as u32).to_le_bytes());
    glb.extend(0x004E_4942u32.to_le_bytes());
    glb.extend(bin);
    glb
}

type M = [[f64; 4]; 4];

fn mul(a: &M, b: &M) -> M {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|i| a[r][i] * b[i][c]).sum()))
}

fn trs(t: [f64; 3], q: [f64; 4], s: [f64; 3]) -> M {
    let [x, y, z, w] = q;
    let r = [
        [1. - 2. * (y * y + z * z), 2. * (x * y - z * w), 2. * (x * z + y * w)],
        [2. * (x * y + z * w), 1. - 2. * (x * x + z * z), 2. * (y * z - x * w)],
        [2. * (x * z - y * w), 2. * (y * z + x * w), 1. - 2. * (x * x + y * y)],
    ];
    std::array::from_fn(|i| {
        std::array::from_fn(|j| match (i, j) {
            (3, 3) => 1.0,
            (3, _) => 0.0,
            (_, 3) => t[i],
            _ => r[i][j] * s[j],
        })
    })
}

/// Inverse of turn, uniform scale and move, column by column.
fn inverse_columns(m: &M) -> Vec<f32> {
    let size = (0..3).map(|r| m[r][0] * m[r][0]).sum::<f64>();
    let rows: [[f64; 3]; 3] = std::array::from_fn(|r| std::array::from_fn(|c| m[c][r] / size));
    let mut out = Vec::new();
    for c in 0..3 {
        out.extend((0..3).map(|r| rows[r][c] as f32));
        out.push(0.0);
    }
    out.extend((0..3).map(|r| -(0..3).map(|i| rows[r][i] * m[i][3]).sum::<f64>() as f32));
    out.push(1.0);
    out
}

fn bind_matrices(half: f64) -> Vec<f32> {
    let armature = trs([0.; 3], [half, 0., 0., half], [0.5; 3]);
    let hips = mul(&armature, &trs([0., 1., 0.], [0., 0., half, half], [1.; 3]));
    let spine = mul(&hips, &trs([0.5, 0., 0.], [0., 0., 0., 1.], [2.; 3]));
    [inverse_columns(&hips), inverse_columns(&spine)].concat()
}

fn chunks(glb: &[u8]) -> (Value, &[u8]) {
    let len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    (serde_json::from_slice(&glb[20..20 + len]).unwrap(), &glb[28 + len..])
}

fn read(json: &Value, bin: &[u8], index: &Value) -> Vec<f32> {
    let acc = &json["accessors"][index.as_u64().unwrap() as usize];
    let width = match acc["type"].as_str().unwrap() {
        "SCALAR" => 1,
        "VEC3" => 3,
        "VEC4" => 4,
        _ => 16,
    };
    let at = json["bufferViews"][acc["bufferView"].as_u64().unwrap() as usize]["byteOffset"].as_u64().unwrap_or(0) as usize;
    let n = acc["count"].as_u64().unwrap() as usize * width;
    if acc["componentType"] == 5123 {
        return bin[at..at + n * 2].chunks_exact(2).map(|b| f32::from(u16::from_le_bytes(b.try_into().unwrap()))).collect();
    }
    bin[at..at + n * 4].chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect()
}

fn node<'a>(json: &'a Value, name: &str) -> &'a Value {
    json["nodes"].as_array().unwrap().iter().find(|n| n["name"] == name).unwrap()
}

/// Local move, turn and scale of a joint.
fn rest(json: &Value, name: &str) -> Vec<f64> {
    let node = node(json, name);
    let get = |key: &str, or: &[f64]| -> Vec<f64> {
        node[key].as_array().map_or(or.to_vec(), |a| a.iter().map(|v| v.as_f64().unwrap()).collect())
    };
    [get("translation", &[0.; 3]), get("rotation", &[0., 0., 0., 1.]), get("scale", &[1.; 3])].concat()
}

/// Keys of every channel, by bone and path.
fn keys(glb: &[u8], clip: &str) -> BTreeMap<String, (String, Vec<f32>, Vec<f32>)> {
    let (json, bin) = chunks(glb);
    let anim = json["animations"].as_array().unwrap().iter().find(|a| a["name"] == clip).unwrap();
    anim["channels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let sampler = &anim["samplers"][c["sampler"].as_u64().unwrap() as usize];
            let bone = json["nodes"][c["target"]["node"].as_u64().unwrap() as usize]["name"].as_str().unwrap();
            (
                format!("{bone} {}", c["target"]["path"].as_str().unwrap()),
                (
                    sampler["interpolation"].as_str().unwrap().to_string(),
                    read(&json, bin, &sampler["input"]),
                    read(&json, bin, &sampler["output"]),
                ),
            )
        })
        .collect()
}

/// Position and weight per bone of every corner of the body, in triangle order.
fn corners(glb: &[u8]) -> Vec<([f32; 3], BTreeMap<String, f32>)> {
    let (json, bin) = chunks(glb);
    let body = node(&json, "body");
    let names: Vec<&str> = json["skins"][0]["joints"]
        .as_array()
        .unwrap()
        .iter()
        .map(|j| json["nodes"][j.as_u64().unwrap() as usize]["name"].as_str().unwrap())
        .collect();
    let prim = &json["meshes"][body["mesh"].as_u64().unwrap() as usize]["primitives"][0];
    let of = |key: &str| read(&json, bin, &prim["attributes"][key]);
    let (at, joints, weights) = (of("POSITION"), of("JOINTS_0"), of("WEIGHTS_0"));
    let order: Vec<usize> = if prim["indices"].is_null() {
        (0..at.len() / 3).collect()
    } else {
        read(&json, bin, &prim["indices"]).iter().map(|&v| v as usize).collect()
    };
    order
        .iter()
        .map(|&v| {
            let own = (0..4).filter(|c| weights[v * 4 + c] > 0.0);
            let own = own.map(|c| (names[joints[v * 4 + c] as usize].to_string(), weights[v * 4 + c])).collect();
            ([at[v * 3], at[v * 3 + 1], at[v * 3 + 2]], own)
        })
        .collect()
}

fn close(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
}

#[test]
fn an_unchanged_rig_comes_back_the_same() {
    let source = hero();
    let out = written(&eval(&source, "load_rig(\"hero.glb\")").unwrap());
    let ((a, a_bin), (b, b_bin)) = (chunks(&source), chunks(&out));
    let joints: Vec<&str> = b["skins"][0]["joints"]
        .as_array()
        .unwrap()
        .iter()
        .map(|j| b["nodes"][j.as_u64().unwrap() as usize]["name"].as_str().unwrap())
        .collect();
    assert_eq!(joints, ["Hips", "Spine"]);
    for bone in joints {
        assert!(close(&rest(&a, bone), &rest(&b, bone)), "{bone}: {:?}", rest(&b, bone));
    }
    let child = node(&b, "Hips")["children"][0].as_u64().unwrap() as usize;
    assert_eq!(b["nodes"][child]["name"], "Spine");
    assert!(node(&b, "Rig")["matrix"].is_array(), "the armature keeps its name, turn and size");
    let binds = |json: &Value, bin: &[u8]| read(json, bin, &json["skins"][0]["inverseBindMatrices"]);
    for (x, y) in binds(&a, a_bin).iter().zip(binds(&b, b_bin)) {
        assert!((x - y).abs() < 1e-5, "{x} {y}");
    }
    assert_eq!(keys(&source, "walk"), keys(&out, "walk"));
    // Places that coincide keep the weights of their own triangle.
    let (before, after) = (corners(&source), corners(&out));
    assert_eq!(before.len(), after.len());
    for (x, y) in before.iter().zip(&after) {
        assert_eq!(x.1, y.1);
        assert!(x.0.iter().zip(y.0).all(|(p, q)| (p - q).abs() < 1e-5), "{x:?} {y:?}");
    }
}

#[test]
fn a_twist_bone_changes_only_itself_and_what_it_holds() {
    let source = hero();
    let plain = written(&eval(&source, "load_rig(\"hero.glb\")").unwrap());
    let src = "load_rig(\"hero.glb\")\n\
        bone(\"Twist\", \"Spine\", (0, 0, 0), (0, 0, 0.2))\n\
        weight(\"body\", \"Twist\", (0, 0, 0), 0.5)";
    let out = written(&eval(&source, src).unwrap());
    let ((a, _), (b, _)) = (chunks(&plain), chunks(&out));
    for bone in ["Hips", "Spine"] {
        assert_eq!(rest(&a, bone), rest(&b, bone));
    }
    assert_eq!(b["skins"][0]["joints"].as_array().unwrap().len(), 3);
    assert_eq!(keys(&plain, "walk"), keys(&out, "walk"));
    let mut held = 0;
    for (x, y) in corners(&plain).iter().zip(corners(&out)) {
        assert_eq!(x.0, y.0);
        if x.0.iter().all(|c| c.abs() < 1e-5) {
            assert_eq!(y.1.keys().collect::<Vec<_>>(), ["Twist"]);
            held += 1;
        } else {
            assert_eq!(x.1, y.1);
        }
    }
    assert_eq!(held, 1);
}

#[test]
fn a_loaded_bone_can_be_moved_and_keyed() {
    let source = hero();
    let src = "load_rig(\"hero.glb\")\n\
        bone(\"Hips\", \"\", (0, 0, 0.75), (0, 0, 1))\n\
        key(\"walk\", 0, \"Spine\", (0, 0, 0))\n\
        key(\"walk\", 1, \"Spine\", (0, 0, 90))";
    let scene = eval(&source, src).unwrap();
    let out = written(&scene);
    let (a, b) = (keys(&source, "walk"), keys(&out, "walk"));
    assert_eq!(a["Hips rotation"], b["Hips rotation"]);
    // The spine's keys replace its loaded ones, here with a turn only.
    assert!(b.contains_key("Spine rotation"));
    assert_ne!(a.get("Spine translation"), b.get("Spine translation"));
    // The hips' offsets move with the bone: the same change on every key.
    let (x, y) = (&a["Hips translation"].2, &b["Hips translation"].2);
    let shift: Vec<f32> = (3..6).map(|i| y[i] - x[i]).collect();
    assert!(shift.iter().any(|s| s.abs() > 0.1));
    for key in 0..3 {
        for c in 0..3 {
            assert_eq!(x[key * 9 + c], y[key * 9 + c], "tangents stay");
            assert!((y[key * 9 + 3 + c] - x[key * 9 + 3 + c] - shift[c]).abs() < 1e-6);
        }
    }
    let error = eval(&source, "load_rig(\"hero.glb\")\nbone(\"Spine\", \"\", (0, 0, 1), (0, 0, 2))").err().unwrap();
    assert!(error.contains("parent cannot be changed"), "{error}");
}

#[test]
fn what_cannot_be_loaded_is_said() {
    let source = hero();
    let late = eval(&source, "bone(\"A\", \"\", (0, 0, 0), (0, 0, 1))\nload_rig(\"hero.glb\")").err().unwrap();
    assert!(late.contains("before the first bone"), "{late}");
    let plain = eval(&source, "load_scene(\"hero.glb\")").unwrap();
    let bare = plain.export_scene_glb_bytes(true).unwrap();
    let none = eval(&bare, "load_rig(\"hero.glb\")").err().unwrap();
    assert!(none.contains("no skin"), "{none}");
    // Cut or damaged files are refused, not read past their end.
    for len in (0..source.len()).step_by(97) {
        assert!(eval(&source[..len], "load_rig(\"hero.glb\")").is_err());
    }
}
