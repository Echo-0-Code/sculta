//! Morph targets (shape keys) of a rigged export: named vertex offsets of a part, written as glTF
//! morph targets with `extras.targetNames`, and the weight keys of clips.

use crate::export::{pack_glb_primitives, PackedGlbPrim};
use crate::math::Vec3;
use crate::mesh::PolyMesh;
use crate::rig::{Clip, Rig};
use crate::rig_export::{accessor, floats, push, yup};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

/// A named variant of a part: where each of its vertices moves at full weight.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Shape {
    pub name: String,
    pub part: String,
    /// One offset per vertex of the part, in model units.
    pub offsets: Vec<[f64; 3]>,
}

impl Shape {
    /// The offsets that turn `base` into `variant`, which must have the same vertices in the same
    /// order and the same faces.
    pub fn between(name: &str, part: &str, base: &PolyMesh, variant: &PolyMesh) -> Result<Self, String> {
        let counts = |m: &PolyMesh| (m.verts.len(), m.faces.len());
        if counts(base) != counts(variant) {
            let ((v0, f0), (v1, f1)) = (counts(base), counts(variant));
            return Err(format!(
                "shape '{name}' has {v1} vertices and {f1} faces, but part '{part}' has {v0} and {f0}; \
                 only move vertices (move, scale, deform without subdivs), do not add or cut any"
            ));
        }
        if base.faces.iter().zip(&variant.faces).any(|(a, b)| a.verts != b.verts) {
            return Err(format!("shape '{name}' has the faces of part '{part}' in another order"));
        }
        let offsets = base.verts.iter().zip(&variant.verts).map(|(&a, &b)| (b - a).to_array()).collect();
        Ok(Self { name: name.into(), part: part.into(), offsets })
    }
}

/// The shapes of one part, in the order they were defined.
fn of_part<'a>(rig: &'a Rig, part: &'a str) -> impl Iterator<Item = &'a Shape> + 'a {
    rig.shapes.iter().filter(move |s| s.part == part)
}

/// Every shape must fit the part it is exported with.
pub(crate) fn check(rig: &Rig, part: &str, mesh: &PolyMesh) -> Result<(), String> {
    match of_part(rig, part).find(|s| s.offsets.len() != mesh.verts.len()) {
        Some(s) => Err(format!(
            "shape '{}' was made for {} vertices, but part '{part}' now has {}; define shapes after the part is finished",
            s.name,
            s.offsets.len(),
            mesh.verts.len()
        )),
        None => Ok(()),
    }
}

/// Bones and weights per vertex of a mesh.
pub(crate) type VertexWeights = Vec<Vec<(usize, f64)>>;

/// A number per vertex that differs where the part's shapes or loaded weights move two vertices
/// differently. The writer welds vertices that look alike at rest; closed lips must not be welded
/// together.
pub(crate) fn weld_classes(rig: &Rig, part: &str, weights: Option<&VertexWeights>) -> Option<Vec<u32>> {
    let shapes: Vec<&Shape> = of_part(rig, part).collect();
    let count = shapes.first().map(|s| s.offsets.len()).or(weights.map(Vec::len))?;
    let mut ids: HashMap<Vec<u64>, u32> = HashMap::new();
    Some(
        (0..count)
            .map(|v| {
                // Adding zero makes -0 and 0 the same.
                let mut key: Vec<u64> = shapes.iter().flat_map(|s| s.offsets[v]).map(|c| (c + 0.0).to_bits()).collect();
                key.extend(weights.iter().flat_map(|all| &all[v]).flat_map(|(b, w)| [*b as u64, w.to_bits()]));
                let next = ids.len() as u32;
                *ids.entry(key).or_insert(next)
            })
            .collect(),
    )
}

/// Position and normal change of every written vertex at full weight, Y-up metres.
pub(crate) struct Target {
    pub name: String,
    /// Place of the name among the rig's shapes, which orders the targets of a joined mesh.
    pub rank: usize,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
}

/// Which corners share a normal at rest: the vertex and its rest normal.
type Smooth = (usize, [i64; 3]);

/// The normal of each group of corners once `verts` replace the mesh's own, weighted by the angle
/// of each corner. The groups come from the rest pose, so a shape never adds or removes an edge.
fn smooth_normals(mesh: &PolyMesh, verts: &[Vec3], groups: &[Smooth]) -> HashMap<Smooth, Vec3> {
    let mut sums: HashMap<Smooth, Vec3> = HashMap::new();
    let mut corner = 0;
    for face in &mesh.faces {
        let p: Vec<Vec3> = face.verts.iter().map(|&v| verts[v]).collect();
        let n = p.len();
        let normal = (0..n).fold(Vec3::ZERO, |s, i| s + (p[i] - p[0]).cross(p[(i + 1) % n] - p[0])).normalized();
        for i in 0..n {
            let (a, b) = (p[(i + 1) % n] - p[i], p[(i + n - 1) % n] - p[i]);
            *sums.entry(groups[corner]).or_insert(Vec3::ZERO) += normal * a.cross(b).len().atan2(a.dot(b));
            corner += 1;
        }
    }
    sums
}

/// The morph targets of a part over the vertices of all its written primitives, one after another.
pub(crate) fn targets(rig: &Rig, part: &str, mesh: &PolyMesh, packed: &[PackedGlbPrim], k: f64) -> Vec<Target> {
    if of_part(rig, part).next().is_none() {
        return Vec::new();
    }
    let total: usize = packed.iter().map(|p| p.positions.len()).sum();
    let (corner_normals, starts) = mesh.compute_corner_normals_flat();
    let vertices = mesh.faces.iter().flat_map(|f| f.verts.iter().copied());
    let groups: Vec<Smooth> = vertices
        .zip(&corner_normals)
        .map(|(v, n)| (v, [n.x, n.y, n.z].map(|c| (c * 1e4).round() as i64)))
        .collect();
    let rest = smooth_normals(mesh, &mesh.verts, &groups);
    of_part(rig, part)
        .map(|shape| {
            let verts: Vec<Vec3> =
                mesh.verts.iter().zip(&shape.offsets).map(|(&v, &o)| v + Vec3::from_array(o)).collect();
            let moved = smooth_normals(mesh, &verts, &groups);
            let rank = rig.shapes.iter().position(|s| s.name == shape.name).unwrap_or_default();
            let mut out =
                Target { name: shape.name.clone(), rank, positions: vec![[0.0; 3]; total], normals: vec![[0.0; 3]; total] };
            let mut first = 0;
            for prim in packed {
                for (&vertex, &(face, corner)) in prim.indices.iter().zip(&prim.corners) {
                    let group = groups[starts[face as usize] + corner as usize];
                    let at = first + vertex as usize;
                    out.positions[at] = yup(shape.offsets[group.0].map(|c| c * k)).map(|c| c as f32);
                    let (from, to) = (rest[&group], moved[&group]);
                    if from.len_sq() > 1e-18 && to.len_sq() > 1e-18 {
                        let change = yup((to.normalized() - from.normalized()).to_array()).map(|c| c as f32);
                        if change.iter().any(|c| c.abs() > 1e-5) {
                            out.normals[at] = change;
                        }
                    }
                }
                first += prim.positions.len();
            }
            out
        })
        .collect()
}

/// The primitives the writer makes of a part, with the corner each index came from.
pub(crate) fn pack(mesh: &PolyMesh, k: f64, classes: Option<&Vec<u32>>) -> Vec<PackedGlbPrim> {
    let none;
    let classes = match classes {
        Some(classes) => classes,
        None => {
            none = vec![0; mesh.verts.len()];
            &none
        }
    };
    pack_glb_primitives(mesh, true, k, Some(classes))
}

/// Joints and weights of the written vertices of one primitive, from the mesh vertices they are.
pub(crate) fn written_weights(mesh: &PolyMesh, prim: &PackedGlbPrim, weights: &VertexWeights) -> (Vec<u16>, Vec<f32>) {
    let mut joints = vec![0u16; prim.positions.len() * 4];
    let mut out = vec![0.0f32; prim.positions.len() * 4];
    for (&vertex, &(face, corner)) in prim.indices.iter().zip(&prim.corners) {
        let own = &weights[mesh.faces[face as usize].verts[corner as usize]];
        for (slot, (bone, weight)) in own.iter().filter(|(_, w)| *w as f32 > 0.0).take(4).enumerate() {
            joints[vertex as usize * 4 + slot] = *bone as u16;
            out[vertex as usize * 4 + slot] = *weight as f32;
        }
    }
    // A vertex no triangle uses goes with one in the same place, or with the first bone.
    let place = |v: usize| prim.positions[v].map(f32::to_bits);
    let mut placed: HashMap<[u32; 3], usize> = HashMap::new();
    for &v in &prim.indices {
        placed.entry(place(v as usize)).or_insert(v as usize);
    }
    for v in (0..prim.positions.len()).filter(|v| !prim.indices.is_empty() && out[v * 4..v * 4 + 4] == [0.0; 4]).collect::<Vec<_>>() {
        match placed.get(&place(v)).copied().filter(|&from| out[from * 4] > 0.0) {
            Some(from) => {
                joints.copy_within(from * 4..from * 4 + 4, v * 4);
                out.copy_within(from * 4..from * 4 + 4, v * 4);
            }
            None => out[v * 4] = 1.0,
        }
    }
    (joints, out)
}

/// Add `targets` to a mesh whose primitives hold `counts` vertices each.
pub(crate) fn write_targets(json: &mut Value, bin: &mut Vec<u8>, mesh: usize, counts: &[usize], targets: &[Target]) {
    if targets.is_empty() {
        return;
    }
    let mut first = 0;
    for (p, &count) in counts.iter().enumerate() {
        let list: Vec<Value> = targets
            .iter()
            .map(|t| {
                let range = first..first + count;
                let position = offsets_accessor(json, bin, &t.positions[range.clone()]);
                let normal = offsets_accessor(json, bin, &t.normals[range]);
                json!({"POSITION": position, "NORMAL": normal})
            })
            .collect();
        json["meshes"][mesh]["primitives"][p]["targets"] = json!(list);
        first += count;
    }
    json["meshes"][mesh]["weights"] = json!(vec![0.0; targets.len()]);
    json["meshes"][mesh]["extras"]["targetNames"] = json!(targets.iter().map(|t| &t.name).collect::<Vec<_>>());
}

/// Offsets as a sparse accessor (most vertices of a face shape do not move), or a plain one when
/// that is smaller.
fn offsets_accessor(json: &mut Value, bin: &mut Vec<u8>, values: &[[f32; 3]]) -> usize {
    let wide = |v: &mut dyn Iterator<Item = &[f32; 3]>| floats(v.flatten().map(|c| f64::from(*c)).collect::<Vec<_>>());
    let mut moved: Vec<usize> = (0..values.len()).filter(|&i| values[i] != [0.0; 3]).collect();
    if moved.is_empty() {
        moved.push(0);
    }
    let bound = |pick: fn(f32, f32) -> f32| {
        values.iter().skip(1).fold(values[0], |b, v| std::array::from_fn(|i| pick(b[i], v[i])))
    };
    let (min, max) = (bound(f32::min), bound(f32::max));
    let index = if moved.len() * 4 < values.len() * 3 {
        let mut view = |bin: &mut Vec<u8>, data: &[u8]| {
            while bin.len() % 4 != 0 {
                bin.push(0);
            }
            let at = bin.len();
            bin.extend_from_slice(data);
            push(json, "bufferViews", json!({"buffer": 0, "byteOffset": at, "byteLength": data.len()}))
        };
        let indices: Vec<u8> = moved.iter().flat_map(|&i| (i as u32).to_le_bytes()).collect();
        let indices = view(bin, &indices);
        let data = view(bin, &wide(&mut moved.iter().map(|&i| &values[i])));
        push(
            json,
            "accessors",
            json!({
                "componentType": 5126, "count": values.len(), "type": "VEC3",
                "sparse": {
                    "count": moved.len(),
                    "indices": {"bufferView": indices, "componentType": 5125},
                    "values": {"bufferView": data}
                }
            }),
        )
    } else {
        accessor(json, bin, &wide(&mut values.iter()), 5126, values.len(), "VEC3", Some(34962))
    };
    json["accessors"][index]["min"] = json!(min);
    json["accessors"][index]["max"] = json!(max);
    index
}

/// Samplers and channels of a clip's shape weights: one `weights` channel per mesh node that has
/// any of the clip's shapes.
pub(crate) fn weight_channels(clip: &Clip, json: &mut Value, bin: &mut Vec<u8>, samplers: &mut Vec<Value>, channels: &mut Vec<Value>) {
    let mut times: Vec<f64> = clip.shapes.values().flatten().map(|k| k[0]).chain([0.0, clip.duration()]).collect();
    times.sort_by(f64::total_cmp);
    // Times are stored as f32, which must still increase strictly.
    times.dedup_by(|a, b| *a - *b < 1e-4);
    let nodes = json["nodes"].as_array().map_or(0, Vec::len);
    let mut input = None;
    for node in 0..nodes {
        let Some(mesh) = json["nodes"][node]["mesh"].as_u64() else { continue };
        let names: Vec<String> = json["meshes"][mesh as usize]["extras"]["targetNames"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| n.as_str().map(str::to_string))
            .collect();
        if !names.iter().any(|n| clip.shapes.contains_key(n)) {
            continue;
        }
        let input = *input.get_or_insert_with(|| {
            let index = accessor(json, bin, &floats(times.iter().copied()), 5126, times.len(), "SCALAR", None);
            json["accessors"][index]["min"] = json!([times[0] as f32]);
            json["accessors"][index]["max"] = json!([times[times.len() - 1] as f32]);
            index
        });
        let values = times.iter().flat_map(|&t| names.iter().map(move |n| clip.shape_weight(n, t)));
        let output = accessor(json, bin, &floats(values), 5126, times.len() * names.len(), "SCALAR", None);
        channels.push(json!({"sampler": samplers.len(), "target": {"node": node, "path": "weights"}}));
        samplers.push(json!({"input": input, "output": output, "interpolation": "LINEAR"}));
    }
}
