//! Shapes of a rigged export: glTF morph targets, weight keys, and bone names per engine.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "tests")]

use sculta_core::bone_names::BoneNames;
use sculta_core::{GameReady, Scene};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::Value;

// Two lips that touch along z = 0: their vertices there differ only in where the shapes move them.
const LIPS: &str = r#"
top = box(2, 1, 1, at=(0, 0, 0.5)) | mat("red", color=(1, 0, 0))
lips = box(2, 1, 1, at=(3, 0, 0.5)) | add(box(2, 1, 1, at=(3, 3, 0.5))) | mat("blue", color=(0, 0, 1))
bone("Head", "", (0, 0, 0), (0, 0, 1))
bind("top", "Head")
bind("lips", "Head")
shape("open", "top", top | move(0, 0, 0.5))
shape("open", "lips", at=[(2, -0.5, 0), (4, -0.5, 0)], radius=0.5, move=(0, 0, -1))
shape("wide", "lips", lips | scale(1.5, 1, 1))
key("talk", 0.0, "open", 0, "Head", (0, 0, 0))
key("talk", 1.0, "open", 1, "wide", 0.5)
"#;

fn eval(src: &str) -> Result<Scene, String> {
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, src).map_err(|e| e.to_string())?;
    Ok(scene)
}

fn chunks(glb: &[u8]) -> (Value, &[u8]) {
    let len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    (serde_json::from_slice(&glb[20..20 + len]).unwrap(), &glb[28 + len..])
}

fn view(json: &Value, bin: &[u8], index: &Value, count: usize) -> Vec<f32> {
    let at = json["bufferViews"][index.as_u64().unwrap() as usize]["byteOffset"].as_u64().unwrap() as usize;
    bin[at..at + count * 4].chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect()
}

fn read(json: &Value, bin: &[u8], accessor: &Value, per: usize) -> Vec<Vec<f32>> {
    let acc = &json["accessors"][accessor.as_u64().unwrap() as usize];
    let count = acc["count"].as_u64().unwrap() as usize;
    let sparse = &acc["sparse"];
    if sparse.is_null() {
        return view(json, bin, &acc["bufferView"], count * per).chunks(per).map(<[f32]>::to_vec).collect();
    }
    let moved = sparse["count"].as_u64().unwrap() as usize;
    let mut out = vec![vec![0.0; per]; count];
    let values = view(json, bin, &sparse["values"]["bufferView"], moved * per);
    for (i, v) in view(json, bin, &sparse["indices"]["bufferView"], moved).iter().zip(values.chunks(per)) {
        out[i.to_bits() as usize] = v.to_vec();
    }
    out
}

/// Every vertex of every mesh as rest position followed by its offset in `open` and in `wide`.
fn vertices(json: &Value, bin: &[u8]) -> Vec<Vec<f32>> {
    let mut out = Vec::new();
    for mesh in json["nodes"].as_array().unwrap().iter().filter_map(|n| n["mesh"].as_u64()) {
        let mesh = &json["meshes"][mesh as usize];
        let names: Vec<&str> = mesh["extras"]["targetNames"].as_array().unwrap().iter().map(|n| n.as_str().unwrap()).collect();
        for p in mesh["primitives"].as_array().unwrap() {
            assert_eq!(p["targets"].as_array().unwrap().len(), names.len());
            let mut rows = read(json, bin, &p["attributes"]["POSITION"], 3);
            for shape in ["open", "wide"] {
                let moved = names.iter().position(|n| *n == shape).map(|i| read(json, bin, &p["targets"][i]["POSITION"], 3));
                for (i, row) in rows.iter_mut().enumerate() {
                    row.extend(moved.as_ref().map_or(vec![0.0; 3], |m| m[i].clone()));
                }
            }
            out.extend(rows);
        }
    }
    out
}

#[test]
fn shapes_become_named_morph_targets_with_the_same_vertex_order_when_joined() {
    let scene = eval(LIPS).unwrap();
    let parts = scene.export_rigged_glb(&scene.rig).unwrap();
    let (json, bin) = chunks(&parts.bytes);
    let game = GameReady { atlas_size: 128, roughness_map: false };
    let joined = scene.export_rigged_glb_with(&scene.rig, Some(&game)).unwrap();
    let (joined_json, joined_bin) = chunks(&joined.bytes);
    assert_eq!(joined_json["meshes"].as_array().unwrap().len(), 1);
    assert_eq!(joined_json["meshes"][0]["extras"]["targetNames"], serde_json::json!(["open", "wide"]));

    let (apart, together) = (vertices(&json, bin), vertices(&joined_json, joined_bin));
    assert!(together.len() >= apart.len());
    assert_eq!(together[..apart.len()], apart[..]);
    // Half a unit up in Z is half a unit up in glTF's Y, for the whole part.
    assert!(apart.iter().filter(|v| v[3..6] == [0.0, 0.5, 0.0]).count() >= 24);
    // The brush pulls its two centres down in full and leaves the far box alone.
    assert!(apart.iter().any(|v| v[..3] == [2.0, 0.0, 0.5] && v[3..6] == [0.0, -1.0, 0.0]));
    assert!(apart.iter().filter(|v| v[2] < -2.0).all(|v| v[3..6] == [0.0; 3]));
}

#[test]
fn weight_keys_animate_every_mesh_that_has_the_shape() {
    let scene = eval(LIPS).unwrap();
    for game in [None, Some(GameReady { atlas_size: 128, roughness_map: false })] {
        let glb = scene.export_rigged_glb_with(&scene.rig, game.as_ref()).unwrap();
        let (json, bin) = chunks(&glb.bytes);
        let talk = &json["animations"][0];
        let channels: Vec<&Value> =
            talk["channels"].as_array().unwrap().iter().filter(|c| c["target"]["path"] == "weights").collect();
        assert_eq!(channels.len(), if game.is_some() { 1 } else { 2 });
        for c in channels {
            let mesh = json["nodes"][c["target"]["node"].as_u64().unwrap() as usize]["mesh"].as_u64().unwrap();
            let shapes = json["meshes"][mesh as usize]["extras"]["targetNames"].as_array().unwrap().len();
            let sampler = &talk["samplers"][c["sampler"].as_u64().unwrap() as usize];
            assert_eq!(read(&json, bin, &sampler["input"], 1), [[0.0], [1.0]]);
            // "wide" has one key, which holds for the whole clip.
            let want: Vec<f32> = if shapes == 2 { vec![0.0, 0.5, 1.0, 0.5] } else { vec![0.0, 1.0] };
            assert_eq!(read(&json, bin, &sampler["output"], 1).concat(), want);
        }
    }
}

#[test]
fn a_shape_that_does_not_fit_its_part_is_an_error_that_names_both() {
    let head = "head = box(1, 1, 1)\n";
    for (line, words) in [
        ("shape(\"smile\", \"head\", sphere(1))", vec!["'smile'", "'head'", "8"]),
        ("shape(\"smile\", \"haed\", head)", vec!["haed"]),
        ("shape(\"smile\", \"head\", at=(9, 9, 9), radius=1, move=(0, 0, 1))", vec!["'smile'", "no vertex"]),
        ("shape(\"smile\", \"head\", head, radius=1)", vec!["not both"]),
        ("key(\"talk\", 0, \"smile\", 1)", vec!["unknown shape 'smile'"]),
    ] {
        let error = eval(&format!("{head}{line}\n")).err().unwrap_or_else(|| panic!("{line} should fail"));
        assert!(words.iter().all(|w| error.contains(w)), "{line}: {error}");
    }
    // A part edited after its shapes no longer fits them.
    let late = "bone(\"A\", \"\", (0, 0, 0), (0, 0, 1))\nbind(\"head\", \"A\")\nshape(\"smile\", \"head\", head | move(0, 0, 1))\nhead = sphere(1)\n";
    let scene = eval(&format!("{head}{late}")).unwrap();
    let error = scene.export_rigged_glb(&scene.rig).err().unwrap().to_string();
    assert!(error.contains("'smile'") && error.contains("'head'"), "{error}");
}

#[test]
fn renaming_bones_changes_names_and_nothing_else() {
    let src = r#"
arm = box(0.2, 0.2, 2, at=(0, 0, 1)) | mat("iron", color=(0.3, 0.3, 0.3))
bone("Hips", "", (0, 0, 0), (0, 0, 1))
bone("ElbowL", "Hips", (0, 0, 1), (0, 0, 2))
bone("BrowL", "Hips", (0, 0, 1), (0, 0, 2))
bind("arm", ["Hips", "ElbowL"])
weight("arm", "ElbowL", (0, 0, 2), 0.5)
spring("ElbowL", "ElbowL")
key("bend", 0.0, "ElbowL", (0, 0, 0))
key("bend", 1.0, "ElbowL", (90, 0, 0))
marker("Grip", at=(0, 0, 2), bone="ElbowL")
"#;
    let scene = eval(src).unwrap();
    let keep = scene.export_rigged_glb(&scene.rig).unwrap();
    let (keep_json, keep_bin) = chunks(&keep.bytes);
    for (scheme, hips, elbow) in [
        ("keep", "Hips", "ElbowL"),
        ("godot", "Hips", "LeftLowerArm"),
        ("unity", "Hips", "LeftLowerArm"),
        ("unreal", "pelvis", "lowerarm_l"),
        ("blender", "hips", "forearm.L"),
        ("mixamo", "mixamorig:Hips", "mixamorig:LeftForeArm"),
    ] {
        let plan = BoneNames::scheme(scheme).unwrap().plan(&scene.rig).unwrap();
        let rig = plan.rig(&scene.rig);
        assert_eq!(rig.springs[0]["root"], elbow);
        let glb = plan.scene(&scene).export_rigged_glb(&rig).unwrap();
        let (json, bin) = chunks(&glb.bytes);
        assert_eq!(bin, keep_bin, "{scheme}");
        assert_eq!(json["animations"], keep_json["animations"], "{scheme}");
        let names: Vec<&str> = json["skins"][0]["joints"]
            .as_array()
            .unwrap()
            .iter()
            .map(|j| json["nodes"][j.as_u64().unwrap() as usize]["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, [hips, elbow, "BrowL"], "{scheme}");
    }
}

#[test]
fn a_part_named_like_a_renamed_bone_leaves_the_name_to_the_bone() {
    let scene = eval("head = box(1, 1, 1)\nbone(\"Head\", \"\", (0, 0, 0), (0, 0, 1))\nbind(\"head\", \"Head\")\n").unwrap();
    let path = std::env::temp_dir().join(format!("sculta-names-{}.glb", std::process::id()));
    let names = BoneNames::scheme("unreal").unwrap();
    let notes = scene.export_rigged_glb_path_named(&scene.rig, &path, None, &names).unwrap();
    assert!(notes.iter().any(|n| n.contains("_mesh added: head")), "{notes:?}");
    let bytes = std::fs::read(&path).unwrap();
    let nodes = chunks(&bytes).0["nodes"].clone();
    let named = |name: &str| nodes.as_array().unwrap().iter().filter(|n| n["name"] == name).count();
    assert_eq!((named("head"), named("head_mesh")), (1, 1));
    for end in ["", ".springs.json", ".hitboxes.json"] {
        std::fs::remove_file(format!("{}{end}", path.display())).unwrap();
    }
}
