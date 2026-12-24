//! A loaded model keeps its material's `alphaMode` when it is exported again.
use sculta_core::export::export_mesh_bytes;
use sculta_core::import::read_glb_bytes;
use sculta_core::primitives::make_box;
use sculta_core::{Material, Texture};
use serde_json::{json, Value};

fn material_json(glb: &[u8]) -> Value {
    let len = u32::from_le_bytes([glb[12], glb[13], glb[14], glb[15]]) as usize;
    let gltf: Value = serde_json::from_slice(&glb[20..20 + len]).expect("GLB JSON");
    gltf["materials"][0].clone()
}

/// A textured box as a `.glb` whose material also has `extra`.
fn glb_with(extra: &Value) -> Vec<u8> {
    let mut mesh = make_box(1.0, 1.0, 1.0, 0);
    mesh.materials = vec![Material {
        name: "leaf".into(),
        base_color_tex: Some(Texture {
            name: "leaf".into(),
            mime: "image/png",
            data: b"\x89PNG\r\n\x1a\n".to_vec().into(),
            sampler: [0; 4],
            alpha: Default::default(),
        }),
        ..Material::default()
    }];
    for face in &mut mesh.faces {
        face.uvs = vec![[0.0, 0.0]; face.verts.len()];
    }
    let glb = export_mesh_bytes(&mesh, "glb").expect("export");
    let len = u32::from_le_bytes([glb[12], glb[13], glb[14], glb[15]]) as usize;
    let mut gltf: Value = serde_json::from_slice(&glb[20..20 + len]).expect("GLB JSON");
    for (key, value) in extra.as_object().expect("object") {
        gltf["materials"][0][key] = value.clone();
    }
    let mut text = gltf.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let rest = &glb[20 + len..];
    let mut out = b"glTF".to_vec();
    for n in [2, (20 + text.len() + rest.len()) as u32, text.len() as u32, 0x4E4F_534A] {
        out.extend(n.to_le_bytes());
    }
    out.extend(text);
    out.extend(rest);
    out
}

#[test]
fn alpha_mode_and_cutoff_survive_a_round_trip() {
    for extra in [json!({}), json!({"alphaMode": "BLEND"}), json!({"alphaMode": "MASK", "alphaCutoff": 0.25})] {
        let mesh = read_glb_bytes(&glb_with(&extra)).expect("import");
        let out = material_json(&export_mesh_bytes(&mesh, "glb").expect("export"));
        assert_eq!(out["alphaMode"], extra["alphaMode"], "{extra}");
        assert_eq!(out["alphaCutoff"], extra["alphaCutoff"], "{extra}");
    }
}
