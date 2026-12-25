//! glTF 2.0 sparse accessors must be applied, and malformed ones must fail with an error.
#![allow(clippy::unwrap_used, clippy::type_complexity, reason = "a failed unwrap fails the test")]

use sculta_core::import::read_glb_bytes;
use sculta_core::invariants::MeshInvariants;
use serde_json::{json, Value};

/// Unit cube corners, in an order where the last four form the +Y face.
const CUBE: [[f32; 3]; 8] = [
    [0., 0., 0.],
    [1., 0., 0.],
    [1., 0., 1.],
    [0., 0., 1.],
    [0., 1., 0.],
    [1., 1., 0.],
    [1., 1., 1.],
    [0., 1., 1.],
];
const TRIS: [u16; 36] = [
    0, 1, 2, 0, 2, 3, 4, 7, 6, 4, 6, 5, 0, 4, 5, 0, 5, 1, 3, 2, 6, 3, 6, 7, 0, 3, 7, 0, 7, 4, 1,
    5, 6, 1, 6, 2,
];

struct Doc {
    json: Value,
    bin: Vec<u8>,
}

impl Doc {
    /// A closed unit cube: accessor 0 positions, accessor 1 indices.
    fn cube() -> Self {
        let mut doc = Doc {
            json: json!({
                "asset": {"version": "2.0"},
                "meshes": [{"primitives": [{"attributes": {"POSITION": 0}, "indices": 1}]}],
                "accessors": [],
                "bufferViews": [],
                "buffers": [{}]
            }),
            bin: Vec::new(),
        };
        let pos = doc.view(&floats(CUBE.as_flattened()));
        let idx = doc.view(&shorts(&TRIS));
        doc.json["accessors"] = json!([
            {"bufferView": pos, "componentType": 5126, "count": 8, "type": "VEC3"},
            {"bufferView": idx, "componentType": 5123, "count": 36, "type": "SCALAR"}
        ]);
        doc
    }

    fn view(&mut self, bytes: &[u8]) -> usize {
        self.bin.resize(self.bin.len().next_multiple_of(4), 0);
        let views = self.json["bufferViews"].as_array_mut().unwrap();
        views.push(json!({"buffer": 0, "byteOffset": self.bin.len(), "byteLength": bytes.len()}));
        self.bin.extend_from_slice(bytes);
        views.len() - 1
    }

    /// Make `accessor` sparse, overriding `indices` with `values`.
    fn sparse(&mut self, accessor: usize, indices: &[u32], index_type: u64, values: &[u8]) {
        let width = match index_type {
            5121 => 1,
            5123 => 2,
            _ => 4,
        };
        let raw: Vec<u8> = indices.iter().flat_map(|i| i.to_le_bytes()[..width].to_vec()).collect();
        let at = self.view(&raw);
        let with = self.view(values);
        self.json["accessors"][accessor]["sparse"] = json!({
            "count": indices.len(),
            "indices": {"bufferView": at, "componentType": index_type},
            "values": {"bufferView": with}
        });
    }

    /// Move the four +Y corners to y = 3.
    fn stretch(&mut self, index_type: u64) {
        let moved: Vec<f32> = CUBE[4..].iter().flat_map(|&[x, _, z]| [x, 3., z]).collect();
        self.sparse(0, &[4, 5, 6, 7], index_type, &floats(&moved));
    }

    fn glb(&self) -> Vec<u8> {
        let mut doc = self.json.clone();
        let mut bin = self.bin.clone();
        bin.resize(bin.len().next_multiple_of(4), 0);
        doc["buffers"][0]["byteLength"] = json!(bin.len());
        let mut js = serde_json::to_vec(&doc).unwrap();
        js.resize(js.len().next_multiple_of(4), b' ');
        let mut out = Vec::new();
        let total = (28 + js.len() + bin.len()) as u32;
        for word in [0x4654_6C67, 2, total, js.len() as u32, 0x4E4F_534A] {
            out.extend_from_slice(&u32::to_le_bytes(word));
        }
        out.extend_from_slice(&js);
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
        out.extend_from_slice(&bin);
        out
    }

    fn volume(&self) -> f64 {
        MeshInvariants::compute(&read_glb_bytes(&self.glb()).unwrap()).volume
    }

    fn error(&self) -> String {
        read_glb_bytes(&self.glb()).unwrap_err()
    }
}

fn floats(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

fn shorts(v: &[u16]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

#[test]
fn sparse_positions_apply_for_every_index_type() {
    for index_type in [5121, 5123, 5125] {
        let mut doc = Doc::cube();
        doc.stretch(index_type);
        assert!((doc.volume() - 3.0).abs() < 1e-9, "index type {index_type}");
    }
}

#[test]
fn sparse_positions_over_an_interleaved_base_view() {
    let mut doc = Doc::cube();
    let padded: Vec<f32> = CUBE.iter().flat_map(|&[x, y, z]| [x, y, z, 99.]).collect();
    let view = doc.view(&floats(&padded));
    doc.json["bufferViews"][view]["byteStride"] = json!(16);
    doc.json["accessors"][0]["bufferView"] = json!(view);
    doc.stretch(5123);
    assert!((doc.volume() - 3.0).abs() < 1e-9);
}

#[test]
fn sparse_positions_without_a_base_view_start_at_zero() {
    let mut doc = Doc::cube();
    doc.json["accessors"][0].as_object_mut().unwrap().remove("bufferView");
    let values: Vec<f32> = CUBE[1..].iter().flat_map(|&[x, y, z]| [x, y * 3., z]).collect();
    doc.sparse(0, &[1, 2, 3, 4, 5, 6, 7], 5121, &floats(&values));
    assert!((doc.volume() - 3.0).abs() < 1e-9);
}

#[test]
fn sparse_indices_apply() {
    let mut doc = Doc::cube();
    // Blank the first triangle in the base data, then restore it sparsely.
    let mut base = TRIS;
    base[..3].fill(0);
    let view = doc.view(&shorts(&base));
    doc.json["accessors"][1]["bufferView"] = json!(view);
    doc.sparse(1, &[0, 1, 2], 5121, &shorts(&TRIS[..3]));
    let mesh = read_glb_bytes(&doc.glb()).unwrap();
    assert_eq!(mesh.faces.len(), 12);
}

#[test]
fn sparse_uvs_and_colors_apply() {
    let mut doc = Doc::cube();
    let accessors = doc.json["accessors"].as_array_mut().unwrap();
    accessors.push(json!({"componentType": 5126, "count": 8, "type": "VEC2"}));
    accessors.push(json!({"componentType": 5121, "normalized": true, "count": 8, "type": "VEC3"}));
    doc.json["meshes"][0]["primitives"][0]["attributes"] =
        json!({"POSITION": 0, "TEXCOORD_0": 2, "COLOR_0": 3});
    let all: [u32; 8] = [0, 1, 2, 3, 4, 5, 6, 7];
    doc.sparse(2, &all, 5121, &floats(&[0.25; 16]));
    doc.sparse(3, &all, 5121, &[255, 0, 0].repeat(8));
    let mesh = read_glb_bytes(&doc.glb()).unwrap();
    let face = &mesh.faces[0];
    assert_eq!(face.uvs[0], [0.25, 0.75]);
    for (got, want) in face.colors[0].iter().zip([1.0, 0.0, 0.0, 1.0]) {
        assert!((got - want).abs() < 1e-6, "{:?}", face.colors[0]);
    }
}

#[test]
fn malformed_sparse_data_is_an_error() {
    let broken = |edit: fn(&mut Value)| {
        let mut doc = Doc::cube();
        doc.stretch(5123);
        edit(&mut doc.json);
        doc.error()
    };
    let cases: [(fn(&mut Value), &str); 7] = [
        (|d| d["accessors"][0]["sparse"]["count"] = json!(9), "sparse count"),
        (|d| d["accessors"][0]["count"] = json!(6), "below the accessor count"),
        (|d| d["accessors"][0]["sparse"]["values"]["byteOffset"] = json!(4), "values out of"),
        (|d| d["accessors"][0]["sparse"]["indices"]["bufferView"] = json!(99), "indices out of"),
        (|d| d["accessors"][0]["sparse"]["indices"]["componentType"] = json!(5126), "5121"),
        (|d| d["accessors"][0]["byteOffset"] = json!(u64::MAX), "base data out of"),
        (
            |d| {
                d["accessors"][0].as_object_mut().unwrap().remove("bufferView");
                d["accessors"][0]["count"] = json!(u32::MAX);
            },
            "budget",
        ),
    ];
    for (edit, expected) in cases {
        let error = broken(edit);
        assert!(error.contains(expected), "{expected}: {error}");
    }
    let mut doc = Doc::cube();
    doc.sparse(0, &[5, 4], 5123, &floats(&[0.; 6]));
    assert!(doc.error().contains("must increase"));
}
