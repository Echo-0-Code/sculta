//! `eval --rigged --game-ready`: the flag, its options, and what is refused.
#![allow(clippy::unwrap_used, reason = "tests")]

use std::path::PathBuf;
use std::process::{Command, Output};

const FIGURE: &str = "body = box(1, 1, 2, at=(0, 0, 1)) | mat(\"red\", color=(1, 0, 0))\n\
                      hand = box(0.5, 0.5, 0.5, at=(2, 0, 1)) | mat(\"blue\", color=(0, 0, 1))\n\
                      bone(\"Root\", \"\", (0, 0, 0), (0, 0, 1))\nbone(\"Hand\", \"Root\", (2, 0, 1), (2.5, 0, 1))\n\
                      bind(\"body\", \"Root\")\nbind(\"hand\", \"Hand\")\nmarker(\"Grip\", at=(2, 0, 1.2), bone=\"Hand\")\n";

fn run(name: &str, flags: &[&str]) -> (Output, PathBuf) {
    let dir = std::env::temp_dir().join(format!("sculta-game-ready-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("figure.sculta");
    std::fs::write(&script, FIGURE).unwrap();
    let out = dir.join("figure.glb");
    let output = Command::new(env!("CARGO_BIN_EXE_sculta")).arg("eval").args(flags).arg("--out").arg(&out).arg(&script).output().unwrap();
    (output, out)
}

fn json(glb: &PathBuf) -> serde_json::Value {
    let bytes = std::fs::read(glb).unwrap();
    let len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&bytes[20..20 + len]).unwrap()
}

#[test]
fn game_ready_writes_one_mesh_and_rigged_alone_still_writes_every_part() {
    for (name, flags, meshes, textures) in [
        ("parts", &["--rigged"][..], 2, 0),
        ("game", &["--rigged", "--game-ready", "--atlas-size", "128"][..], 1, 1),
        ("maps", &["--rigged", "--game-ready", "--atlas-size", "128", "--roughness-map"][..], 1, 2),
    ] {
        let (output, glb) = run(name, flags);
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let json = json(&glb);
        assert_eq!(json["meshes"].as_array().unwrap().len(), meshes, "{name}");
        assert_eq!(json["textures"].as_array().map_or(0, Vec::len), textures, "{name}");
        assert!(json["nodes"].as_array().unwrap().iter().any(|n| n["name"] == "Grip"), "{name}");
        std::fs::remove_dir_all(glb.parent().unwrap()).unwrap();
    }
}

#[test]
fn bone_names_come_from_a_scheme_or_a_file() {
    let own = std::env::temp_dir().join(format!("sculta-bone-names-{}.json", std::process::id()));
    std::fs::write(&own, r#"{"names": {"Hand": "Paw"}}"#).unwrap();
    for (name, value, bone) in [("scheme", "godot", "Hand"), ("file", own.to_str().unwrap(), "Paw")] {
        let (output, glb) = run(name, &["--rigged", "--bone-names", value]);
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        assert!(output.status.success(), "{stderr}");
        assert_eq!(stderr.contains("not recognised): Root, Hand"), name == "scheme", "{stderr}");
        assert!(json(&glb)["nodes"].as_array().unwrap().iter().any(|n| n["name"] == bone), "{name}");
        std::fs::remove_dir_all(glb.parent().unwrap()).unwrap();
    }
    std::fs::remove_file(own).unwrap();
}

#[test]
fn misplaced_game_ready_flags_are_usage_errors() {
    for (name, flags) in [
        ("unrigged", &["--scene", "--game-ready"][..]),
        ("size-alone", &["--rigged", "--atlas-size", "512"][..]),
        ("map-alone", &["--rigged", "--roughness-map"][..]),
        ("odd-size", &["--rigged", "--game-ready", "--atlas-size", "1000"][..]),
        ("names-unrigged", &["--scene", "--bone-names", "godot"][..]),
        ("names-unknown", &["--rigged", "--bone-names", "maya"][..]),
        ("too-big", &["--rigged", "--game-ready", "--atlas-size", "4096"][..]),
    ] {
        let (output, glb) = run(name, flags);
        assert_eq!(output.status.code(), Some(2), "{name}: {}", String::from_utf8_lossy(&output.stderr));
        assert!(!glb.exists(), "{name}");
        std::fs::remove_dir_all(glb.parent().unwrap()).unwrap();
    }
}
