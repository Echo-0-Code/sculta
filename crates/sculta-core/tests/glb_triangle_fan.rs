//! glTF primitive mode 6 (TRIANGLE_FAN) must import like the equivalent triangle list.

use sculta_core::import::read_glb_bytes;
use serde_json::json;

#[test]
fn triangle_fan_primitive_is_not_dropped() {
    let mut bin = Vec::new();
    for v in [0f32, 0., 0., 1., 0., 0., 1., 1., 0., 0., 1., 0.] {
        bin.extend_from_slice(&v.to_le_bytes());
    }
    let mut js = serde_json::to_vec(&json!({
        "asset": {"version": "2.0"},
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "mode": 6}]}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3"}],
        "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": 48}],
        "buffers": [{"byteLength": 48}]
    }))
    .unwrap();
    js.resize(js.len().next_multiple_of(4), b' ');
    let mut glb = Vec::new();
    for word in [0x4654_6C67, 2, (28 + js.len() + bin.len()) as u32, js.len() as u32, 0x4E4F_534A] {
        glb.extend_from_slice(&u32::to_le_bytes(word));
    }
    glb.extend_from_slice(&js);
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x004E_4942u32.to_le_bytes());
    glb.extend_from_slice(&bin);

    let mesh = read_glb_bytes(&glb).expect("a fan-only file has triangles");
    assert_eq!(mesh.faces.len(), 2);
}
