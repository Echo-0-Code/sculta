//! Rigged characters: skinned GLB + spring bones + bone hitboxes + a Godot `CharacterBody3D`
//! scene. `compile` merges parts into one static mesh, which would drop the skeleton, so a
//! script with `bone(...)` comes through here instead.

use crate::sidecar::relative_resource_path;
use serde_json::{json, Value};
use sculta_core::scene::Scene;
use std::fmt::Write as _;
use std::path::Path;

/// `tools/lrd/hitboxes.gd`, written beside the scene so it needs nothing else.
pub const HITBOXES_GD: &str = include_str!("../../../tools/lrd/hitboxes.gd");
/// `tools/lrd/springs.gd`.
pub const SPRINGS_GD: &str = include_str!("../../../tools/lrd/springs.gd");

/// Write `out` (skinned .glb), `<out>.springs.json`, `<out>.hitboxes.json`, and with `tscn`
/// a CharacterBody3D scene plus `hitboxes.gd`/`springs.gd` beside it.
pub fn compile_rigged(scene: &Scene, name: &str, out: &Path, tscn: Option<&Path>) -> Result<Value, String> {
    let rig = &scene.rig;
    if rig.is_empty() {
        return Err("no rig: the script defines no bone(...)".into());
    }
    let notes = scene.export_rigged_glb_path(rig, out).map_err(|e| e.to_string())?;
    let hit_path = format!("{}.hitboxes.json", out.display());
    let hits: Value = serde_json::from_str(&std::fs::read_to_string(&hit_path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let mut tscn_written = None;
    if let Some(tscn) = tscn {
        let dir = tscn.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        for (file, text) in [("hitboxes.gd", HITBOXES_GD), ("springs.gd", SPRINGS_GD)] {
            std::fs::write(dir.join(file), text).map_err(|e| e.to_string())?;
        }
        let glb_rel = relative_resource_path(tscn, out);
        let text = character_tscn(name, &glb_rel, &hits);
        std::fs::write(tscn, text).map_err(|e| e.to_string())?;
        tscn_written = Some(tscn.display().to_string());
    }
    Ok(json!({
        "out": out.display().to_string(),
        "hitboxes": hit_path,
        "springs": format!("{}.springs.json", out.display()),
        "tscn": tscn_written,
        "bones": rig.bones.len(),
        "clips": rig.anims.keys().collect::<Vec<_>>(),
        "spring_chains": rig.springs.len(),
        "hitbox_bones": hits["bones"].as_array().map_or(0, Vec::len),
        "notes": notes,
    }))
}

fn character_tscn(name: &str, glb_rel: &str, hits: &Value) -> String {
    let body = &hits["body"];
    let (r, h) = (body["radius"].as_f64().unwrap_or(0.3), body["height"].as_f64().unwrap_or(1.8));
    let c: Vec<f64> = body["centre"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_else(|| vec![0.0, h * 0.5, 0.0]);
    let mut s = String::new();
    let _ = writeln!(s, "[gd_scene load_steps=4 format=3]\n");
    let _ = writeln!(s, "[ext_resource type=\"PackedScene\" path=\"{glb_rel}\" id=\"1_model\"]\n");
    let _ = writeln!(s, "[sub_resource type=\"CapsuleShape3D\" id=\"CapsuleShape3D_body\"]");
    let _ = writeln!(s, "radius = {r:.5}\nheight = {h:.5}\n");
    // Built-in script: relative preloads resolve against this scene's folder.
    let _ = writeln!(s, "[sub_resource type=\"GDScript\" id=\"GDScript_rig\"]");
    let src = format!(
        "extends CharacterBody3D\n\n\
         ## Bone hitboxes (Area3D per bone, meta \"bone\") and spring bones from the Sculta export.\n\
         @export var hitbox_layer := 2\n\
         var hitboxes: Array[Area3D] = []\n\n\
         func _ready() -> void:\n\
         \tvar model := $Model\n\
         \thitboxes = preload(\"hitboxes.gd\").apply(model, _sibling(\"{glb_rel}.hitboxes.json\"), hitbox_layer)\n\
         \tpreload(\"springs.gd\").apply(model, _sibling(\"{glb_rel}.springs.json\"))\n\n\
         func _sibling(rel: String) -> String:\n\
         \treturn rel if rel.begins_with(\"res://\") else scene_file_path.get_base_dir().path_join(rel)\n"
    );
    let _ = writeln!(s, "script/source = \"{}\"\n", src.replace('\\', "\\\\").replace('"', "\\\""));
    let _ = writeln!(s, "[node name=\"{name}\" type=\"CharacterBody3D\"]");
    let _ = writeln!(s, "script = SubResource(\"GDScript_rig\")\n");
    let _ = writeln!(s, "[node name=\"Model\" parent=\".\" instance=ExtResource(\"1_model\")]\n");
    let _ = writeln!(s, "[node name=\"BodyShape\" type=\"CollisionShape3D\" parent=\".\"]");
    let _ = writeln!(
        s,
        "transform = Transform3D(1, 0, 0, 0, 1, 0, 0, 0, 1, {:.5}, {:.5}, {:.5})",
        c.first().unwrap_or(&0.0),
        c.get(1).unwrap_or(&0.0),
        c.get(2).unwrap_or(&0.0)
    );
    let _ = writeln!(s, "shape = SubResource(\"CapsuleShape3D_body\")");
    s
}

#[cfg(test)]
mod tests {

    #[test]
    fn hitboxes_fit_limb_not_torso() {
        let crate::LoadedGameInput::Scene(scene) = crate::load_game_bytes(br#"
fig = union(cyl(0.18, 1.0) | move(0,0,0.9), cyl(0.06, 0.8) | rot(0,90,0) | move(0,0,1.3))
bone("Spine","",(0,0,0.4),(0,0,1.4))
bone("ArmR","Spine",(-0.18,0,1.3),(-0.4,0,1.3))
bind("fig", ["Spine","ArmR"])
"#, "sculta").unwrap() else { panic!() };
        let hits = scene.rig.hitboxes(&scene).unwrap();
        let arm = hits.iter().find(|h| h.bone == "ArmR").unwrap();
        assert!((arm.radius - 0.06).abs() < 0.015, "arm radius {}", arm.radius);
        assert!(arm.height >= 2.0 * arm.radius);
        let spine = hits.iter().find(|h| h.bone == "Spine").unwrap();
        // No ArmL bone, so the spine owns the left arm too: at least the torso radius.
        assert!(spine.radius >= 0.17, "spine radius {}", spine.radius);
    }
}
