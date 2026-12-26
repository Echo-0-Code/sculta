//! Parts of a rigged scene, written as rigid meshes under the joints of a [`Skeleton`].

use crate::atlas;
use crate::check::{check, Checks};
use crate::glb::{index, read, split, Writer};
use crate::hidden::{drop_hidden, Hidden};
use crate::bake::{bake, Part, TextureReport, Textures, ZoneMap};
use crate::math::{apply, cross, determinant, distance, dot, inverse, mul, sub, Mat4, Trs, IDENTITY};
use crate::skeleton::{check_names, Skeleton};
use sculta_core::{Scene, MAX_ATLAS_SIZE};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

/// A script bone further from its joint than this is reported, in metres.
const MOVED: f64 = 1e-4;
/// UV units per metre of the detail textures in UV set 1.
const DETAIL_PER_METRE: f64 = 1.0;
/// UV set 2 everywhere: outside 0..1 the weapon material draws no decal.
const NO_DECAL: [f32; 2] = [2.0, 2.0];

#[derive(Debug, Clone)]
pub struct Options {
    /// Name of the one material.
    pub material: String,
    /// Joint whose mesh node is named `body`. The others are named `mesh_<joint>`.
    pub body: Option<String>,
    /// Side of the texture the atlas is laid out for, in pixels; sets the gap between islands.
    pub atlas_size: u32,
    /// Bake the textures too. Every material must be named after a zone then.
    pub textures: bool,
    /// Drop faces that cannot be seen, and turn faces that only show their back.
    pub drop_hidden: bool,
    /// Zones for materials of other names, when textures are baked.
    pub zones: ZoneMap,
}

impl Default for Options {
    fn default() -> Self {
        Self { material: "m_weapon".into(), body: None, atlas_size: MAX_ATLAS_SIZE, textures: false, drop_hidden: false, zones: ZoneMap::new() }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct MeshReport {
    pub joint: String,
    pub node: String,
    pub triangles: usize,
}

/// A bone or marker of the script that is not where the skeleton has it. The skeleton wins.
#[derive(Debug, Clone, Serialize)]
pub struct Moved {
    pub joint: String,
    pub metres: f64,
}

/// How the parts lie in the atlas, UV set 0.
#[derive(Debug, Clone, Default, Serialize)]
pub struct AtlasReport {
    /// Share of the texture that the model uses.
    pub fill: f64,
    pub islands: usize,
    /// Pieces that lie on the patch of an equal piece.
    pub shared_copies: usize,
    pub pixels_per_metre: f64,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    /// Joints written, with the added ones.
    pub joints: usize,
    /// Bones and markers of the script that the skeleton lacks.
    pub added_joints: Vec<String>,
    pub moved: Vec<Moved>,
    pub meshes: Vec<MeshReport>,
    pub atlas: AtlasReport,
    pub checks: Checks,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub textures: Option<TextureReport>,
    /// Animation clips of the script; this format has none.
    pub clips_left_out: usize,
    /// What was done about faces that cannot be seen.
    pub hidden: Option<Hidden>,
}

#[derive(Debug, Clone)]
pub struct Export {
    pub glb: Vec<u8>,
    pub textures: Option<Textures>,
    pub report: Report,
}

/// Write the parts of `scene` under the joints of `skeleton` they are bound to. Joints keep their
/// exact transform, and every part stays where the script puts it.
pub fn export(scene: &Scene, skeleton: &Skeleton, options: &Options) -> Result<Export, String> {
    if let Some((part, _)) = scene.rig.bind.iter().find(|(_, b)| b.bones().len() != 1) {
        return Err(format!("part '{part}' is bound to several bones; a moving part here follows one joint"));
    }
    let mut seen;
    let mut hidden = None;
    let scene = if options.drop_hidden {
        seen = scene.clone();
        hidden = Some(drop_hidden(&mut seen)?);
        &seen
    } else {
        scene
    };
    let mut atlas = AtlasReport::default();
    let mut laid = Vec::new();
    let metres = scene.unit.meters_per_unit();
    let rigged = scene
        .export_rigged_glb_unwrapped(&scene.rig, &mut |parts| {
            let (report, own_patch) = atlas::unwrap(parts, options.atlas_size, metres)?;
            atlas = report;
            if options.textures {
                laid = parts.iter().zip(own_patch).map(|((name, mesh), own)| (name.to_string(), Arc::clone(mesh), own)).collect();
            }
            Ok(())
        })
        .map_err(|e| e.to_string())?;
    if !rigged.unbound.is_empty() {
        return Err(format!("bind these parts to a joint, or they get lost: {}", rigged.unbound.join(", ")));
    }
    let (json, bin) = split(&rigged.bytes)?;

    let mut skeleton = skeleton.clone();
    let mut report = Report { atlas, checks: check(scene), clips_left_out: rigged.clips, hidden, ..Report::default() };
    add_joints(scene, &json, &mut skeleton, &mut report)?;
    report.joints = skeleton.joints.len();
    if let Some(body) = options.body.as_deref().filter(|b| skeleton.find(b).is_none()) {
        return Err(format!("the skeleton has no joint '{body}' for the body"));
    }

    let mut nodes: Vec<Map<String, Value>> = skeleton.joints.iter().map(|j| joint_node(&j.name, &j.local)).collect();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for (i, j) in skeleton.joints.iter().enumerate() {
        if let Some(p) = j.parent {
            children[p].push(i);
        }
    }
    let mut writer = Writer::default();
    let mut meshes = Vec::new();
    for (joint, triangles) in triangles_by_joint(&json, bin, &skeleton)? {
        let name = &skeleton.joints[joint].name;
        let node = if options.body.as_ref() == Some(name) { "body".to_string() } else { format!("mesh_{name}") };
        let primitive = primitive(&triangles, &skeleton.joints[joint].world, &mut writer)
            .ok_or_else(|| format!("joint '{name}' flattens its parts, so they cannot hang there"))?;
        report.meshes.push(MeshReport { joint: name.clone(), node: node.clone(), triangles: triangles.len() });
        children[joint].push(nodes.len());
        nodes.push(Map::from_iter([("name".into(), json!(node)), ("mesh".into(), json!(meshes.len()))]));
        meshes.push(json!({"name": node, "primitives": [primitive]}));
    }
    for (node, below) in nodes.iter_mut().zip(children).filter(|(_, below)| !below.is_empty()) {
        node.insert("children".into(), json!(below));
    }
    check_names(nodes.iter().filter_map(|n| n["name"].as_str()))?;

    let roots: Vec<usize> = (0..skeleton.joints.len()).filter(|&i| skeleton.joints[i].parent.is_none()).collect();
    let glb = writer.finish(json!({
        "asset": {"version": "2.0", "generator": "sculta-hellforge"},
        "scene": 0,
        "scenes": [{"nodes": roots}],
        "nodes": nodes,
        "meshes": meshes,
        "materials": [{"name": options.material}],
    }))?;
    let mut textures = None;
    if options.textures {
        let parts: Vec<Part> = laid
            .iter()
            .map(|(name, mesh, own_patch)| Part {
                name,
                mesh,
                own_patch,
                joint: scene.rig.bind.get(name).and_then(|b| b.bones().first()).map_or("", String::as_str),
            })
            .collect();
        let (images, spread) = bake(&parts, options.atlas_size, metres, &options.zones)?;
        textures = Some(images);
        report.textures = Some(spread);
    }
    Ok(Export { glb, textures, report })
}

fn joint_node(name: &str, local: &Trs) -> Map<String, Value> {
    let mut node = Map::from_iter([("name".to_string(), json!(name))]);
    let rest = Trs::IDENTITY;
    for (key, value, plain) in [
        ("translation", json!(local.t), local.t == rest.t),
        ("rotation", json!(local.r), local.r == rest.r),
        ("scale", json!(local.s), local.s == rest.s),
    ] {
        if !plain {
            node.insert(key.into(), value);
        }
    }
    node
}

/// Compare the script's bones and markers with the skeleton, and add those that it lacks.
fn add_joints(scene: &Scene, json: &Value, skeleton: &mut Skeleton, report: &mut Report) -> Result<(), String> {
    let nodes = json["nodes"].as_array().map_or(&[][..], Vec::as_slice);
    let mut open: Vec<(usize, Mat4, Option<usize>)> = json["scenes"][0]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(index)
        .rev()
        .map(|i| (i, IDENTITY, None))
        .collect();
    while let Some((i, above, parent)) = open.pop() {
        let node = nodes.get(i).ok_or("the rigged model names a child that it lacks")?;
        if !node["mesh"].is_null() {
            continue;
        }
        let name = node["name"].as_str().unwrap_or_default();
        let world = mul(&above, &node_trs(node).matrix());
        let at = |m: &Mat4| apply(m, [0.0; 3]);
        let joint = match skeleton.find(name) {
            Some(known) => {
                let metres = distance(at(&world), at(&skeleton.joints[known].world));
                if metres > MOVED {
                    report.moved.push(Moved { joint: name.into(), metres });
                }
                Some(known)
            }
            // The node that the exporter hangs all bones from.
            None if scene.rig.bone(name).is_none() && !scene.markers().contains_key(name) => parent,
            None => {
                let parent = parent.ok_or_else(|| {
                    format!("'{name}' is not in the skeleton; give it a parent bone, so that it can be added")
                })?;
                let local = inverse(&skeleton.joints[parent].world)
                    .and_then(|back| Trs::from_matrix(&mul(&back, &world)))
                    .ok_or_else(|| {
                        format!(
                            "'{name}' would be sheared under '{}', which is turned and scaled unevenly; choose another parent",
                            skeleton.joints[parent].name
                        )
                    })?;
                report.added_joints.push(name.into());
                Some(skeleton.push(name, Some(parent), local))
            }
        };
        let below = node["children"].as_array().into_iter().flatten().filter_map(index);
        open.extend(below.collect::<Vec<_>>().into_iter().rev().map(|c| (c, world, joint)));
    }
    Ok(())
}

fn node_trs(node: &Value) -> Trs {
    let mut out = Trs::IDENTITY;
    for (key, to) in [("translation", &mut out.t[..]), ("rotation", &mut out.r[..]), ("scale", &mut out.s[..])] {
        for (to, v) in to.iter_mut().zip(node[key].as_array().into_iter().flatten()) {
            *to = v.as_f64().unwrap_or(*to);
        }
    }
    out
}

/// A corner of a triangle in model space (glTF axes, metres).
#[derive(Clone, Copy)]
struct Corner {
    /// Number of the vertex among those of all parts.
    id: usize,
    position: [f64; 3],
    normal: [f64; 3],
    uv: [f64; 2],
}

/// Every triangle of the parts, sorted by the joint that moves it.
fn triangles_by_joint(json: &Value, bin: &[u8], skeleton: &Skeleton) -> Result<BTreeMap<usize, Vec<[Corner; 3]>>, String> {
    // Joint number of the skin -> joint of the skeleton.
    let joints: Vec<Option<usize>> = json["skins"][0]["joints"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|n| skeleton.find(json["nodes"][index(n)?]["name"].as_str()?))
        .collect();
    let mut out: BTreeMap<usize, Vec<[Corner; 3]>> = BTreeMap::new();
    let mut first = 0;
    for prim in json["meshes"].as_array().into_iter().flatten().flat_map(|m| m["primitives"].as_array().into_iter().flatten()) {
        let get = |name: &str| read(json, bin, &prim["attributes"][name]);
        let (position, normal, uv) = (get("POSITION")?, get("NORMAL")?, get("TEXCOORD_0")?);
        let (slots, weights) = (get("JOINTS_0")?, get("WEIGHTS_0")?);
        let owner = |v: usize| -> Option<usize> {
            let i = (4 * v..4 * v + 4).find(|&i| weights.get(i).is_some_and(|w| *w > 0.999))?;
            *joints.get(slots[i] as usize)?
        };
        let corner = |v: usize| Corner {
            id: first + v,
            position: std::array::from_fn(|i| position[3 * v + i]),
            normal: std::array::from_fn(|i| normal[3 * v + i]),
            uv: std::array::from_fn(|i| uv[2 * v + i]),
        };
        for t in read(json, bin, &prim["indices"])?.chunks_exact(3) {
            let t = [t[0] as usize, t[1] as usize, t[2] as usize];
            let [Some(a), Some(b), Some(c)] = t.map(owner) else {
                return Err("some vertices follow several joints; a moving part here follows one joint".into());
            };
            if a != b || a != c {
                return Err("a face hangs between two joints; a moving part here follows one joint".into());
            }
            out.entry(a).or_default().push(t.map(corner));
        }
        first += position.len() / 3;
    }
    Ok(out)
}

/// Write one mesh in the space of its joint. `None` if the joint flattens space.
fn primitive(triangles: &[[Corner; 3]], world: &Mat4, writer: &mut Writer) -> Option<Value> {
    let back = inverse(world)?;
    let detail = detail_scales(triangles);
    let mut slots: HashMap<usize, u32> = HashMap::new();
    let (mut positions, mut normals, mut uv0, mut uv1) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut indices = Vec::with_capacity(triangles.len() * 3);
    let mirrored = determinant(world) < 0.0;
    for t in triangles {
        // glTF shows the triangles of a mirrored node the other way round.
        let t = if mirrored { [t[0], t[2], t[1]] } else { *t };
        for c in t {
            let next = positions.len() as u32;
            indices.push(*slots.entry(c.id).or_insert_with(|| {
                positions.push(apply(&back, c.position).map(|v| v as f32));
                // Normals go by the inverse transpose of `back`, the transpose of `world`.
                let n: [f64; 3] = std::array::from_fn(|i| (0..3).map(|r| world[r][i] * c.normal[r]).sum());
                let len = dot(n, n).sqrt().max(1e-300);
                normals.push(n.map(|v| (v / len) as f32));
                uv0.push(c.uv.map(|v| v as f32));
                uv1.push(c.uv.map(|v| (v * detail[&c.id]) as f32));
                next
            }));
        }
    }
    let uv2 = vec![NO_DECAL; uv0.len()];
    Some(json!({
        "attributes": {
            "POSITION": writer.attribute(&positions),
            "NORMAL": writer.attribute(&normals),
            "TEXCOORD_0": writer.attribute(&uv0),
            "TEXCOORD_1": writer.attribute(&uv1),
            "TEXCOORD_2": writer.attribute(&uv2),
        },
        "indices": writer.indices(&indices),
        "material": 0,
    }))
}

/// Per vertex, the factor that takes UV set 0 to [`DETAIL_PER_METRE`]. All vertices joined by
/// triangles share one, so that no UV island is torn.
fn detail_scales(triangles: &[[Corner; 3]]) -> HashMap<usize, f64> {
    fn find(up: &mut HashMap<usize, usize>, mut v: usize) -> usize {
        while let Some(&next) = up.get(&v).filter(|&&next| next != v) {
            let above = up.get(&next).copied().unwrap_or(next);
            up.insert(v, above);
            v = next;
        }
        v
    }
    let mut up: HashMap<usize, usize> = triangles.iter().flatten().map(|c| (c.id, c.id)).collect();
    for [a, b, c] in triangles {
        for other in [b, c] {
            let (x, y) = (find(&mut up, a.id), find(&mut up, other.id));
            up.insert(y, x);
        }
    }
    let mut areas: HashMap<usize, (f64, f64)> = HashMap::new();
    for [a, b, c] in triangles {
        let n = cross(sub(b.position, a.position), sub(c.position, a.position));
        let (u, v) = ([b.uv[0] - a.uv[0], b.uv[1] - a.uv[1]], [c.uv[0] - a.uv[0], c.uv[1] - a.uv[1]]);
        let sum = areas.entry(find(&mut up, a.id)).or_default();
        sum.0 += dot(n, n).sqrt();
        sum.1 += (u[0] * v[1] - u[1] * v[0]).abs();
    }
    let ids: Vec<usize> = up.keys().copied().collect();
    ids.into_iter()
        .map(|id| {
            let (surface, chart) = areas.get(&find(&mut up, id)).copied().unwrap_or_default();
            let known = surface > 1e-12 && chart > 1e-14;
            (id, if known { DETAIL_PER_METRE * (surface / chart).sqrt() } else { 1.0 })
        })
        .collect()
}
