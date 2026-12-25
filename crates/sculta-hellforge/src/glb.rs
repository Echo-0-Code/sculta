//! The little of the `.glb` container that this crate reads and writes.

use serde_json::{json, Value};

const FLOAT: u64 = 5126;

pub fn split(glb: &[u8]) -> Result<(Value, &[u8]), String> {
    let chunk = |at: usize| -> Option<&[u8]> {
        let len = u32::from_le_bytes(glb.get(at..at + 4)?.try_into().ok()?) as usize;
        glb.get(at + 8..(at + 8).checked_add(len)?)
    };
    let text = chunk(12).ok_or("truncated .glb")?;
    let json = serde_json::from_slice(text).map_err(|e| format!("glTF JSON: {e}"))?;
    Ok((json, chunk(20 + text.len()).unwrap_or(&[])))
}

pub fn index(v: &Value) -> Option<usize> {
    v.as_u64().and_then(|i| usize::try_from(i).ok())
}

/// The components of an accessor as numbers, `count * components` of them.
pub fn read(json: &Value, bin: &[u8], accessor: &Value) -> Result<Vec<f64>, String> {
    let inner = || -> Option<Vec<f64>> {
        let acc = &json["accessors"][index(accessor)?];
        let view = &json["bufferViews"][index(&acc["bufferView"])?];
        let kind = acc["componentType"].as_u64()?;
        let size = match kind {
            5121 => 1,
            5123 => 2,
            5125 | FLOAT => 4,
            _ => return None,
        };
        let width = match acc["type"].as_str()? {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            _ => return None,
        };
        let start = index(&view["byteOffset"]).unwrap_or(0) + index(&acc["byteOffset"]).unwrap_or(0);
        let stride = index(&view["byteStride"]).unwrap_or(size * width);
        let mut out = Vec::new();
        for i in 0..index(&acc["count"])? {
            for b in bin.get(start + i * stride..start + i * stride + size * width)?.chunks_exact(size) {
                out.push(match kind {
                    FLOAT => f64::from(f32::from_le_bytes(b.try_into().ok()?)),
                    _ => b.iter().rev().fold(0.0, |all, byte| all * 256.0 + f64::from(*byte)),
                });
            }
        }
        Some(out)
    };
    inner().ok_or_else(|| "unreadable accessor in the rigged model".into())
}

/// Accessors, buffer views and the data of a file being written.
#[derive(Default)]
pub struct Writer {
    pub accessors: Vec<Value>,
    pub views: Vec<Value>,
    pub bin: Vec<u8>,
}

impl Writer {
    /// Add a vertex attribute and return its accessor.
    pub fn attribute<const N: usize>(&mut self, values: &[[f32; N]]) -> usize {
        let kind = ["SCALAR", "SCALAR", "VEC2", "VEC3", "VEC4"][N];
        let i = self.push(values.iter().flatten().flat_map(|v| v.to_le_bytes()), 34962, FLOAT, values.len(), kind);
        let ends = |pick: fn(f32, f32) -> f32| -> Vec<f32> {
            (0..N).map(|c| values.iter().map(|v| v[c]).reduce(pick).unwrap_or(0.0)).collect()
        };
        self.accessors[i]["min"] = json!(ends(f32::min));
        self.accessors[i]["max"] = json!(ends(f32::max));
        i
    }

    pub fn indices(&mut self, values: &[u32]) -> usize {
        self.push(values.iter().flat_map(|v| v.to_le_bytes()), 34963, 5125, values.len(), "SCALAR")
    }

    fn push(&mut self, data: impl Iterator<Item = u8>, target: u32, component: u64, count: usize, kind: &str) -> usize {
        // Every component here has 4 bytes, so the data stays aligned.
        let start = self.bin.len();
        self.bin.extend(data);
        self.views.push(json!({"buffer": 0, "byteOffset": start, "byteLength": self.bin.len() - start, "target": target}));
        self.accessors.push(json!({"bufferView": self.views.len() - 1, "componentType": component, "count": count, "type": kind}));
        self.accessors.len() - 1
    }

    /// The finished file; `json` holds everything but the buffers.
    pub fn finish(self, mut json: Value) -> Result<Vec<u8>, String> {
        json["buffers"] = json!([{"byteLength": self.bin.len()}]);
        json["bufferViews"] = json!(self.views);
        json["accessors"] = json!(self.accessors);
        let mut text = serde_json::to_vec(&json).map_err(|e| e.to_string())?;
        text.resize(text.len().next_multiple_of(4), b' ');
        let word = |n: usize| u32::try_from(n).map(u32::to_le_bytes).map_err(|_| "the model is over 4 GB".to_string());
        let mut out = b"glTF\x02\0\0\0".to_vec();
        out.extend(word(28 + text.len() + self.bin.len())?);
        out.extend(word(text.len())?);
        out.extend(b"JSON");
        out.extend(text);
        out.extend(word(self.bin.len())?);
        out.extend(b"BIN\0");
        out.extend(self.bin);
        Ok(out)
    }
}
