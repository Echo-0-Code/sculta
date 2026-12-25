//! Parts as the mesh `texturecraft-bake` and `texturecraft-compose` read.

use crate::mesh::{Face, Material, PolyMesh};
use serde_json::Value;
use texturecraft_geom::glam::{Vec2, Vec3};
use texturecraft_geom::{Mesh, SubMesh};

/// `parts` with the vertices, normals and UVs their `.glb` has: Y up, V down, in the scene's unit.
/// Faces `in_atlas` picks are material 0. The others are material 1, and only cast shade.
pub fn shape_mesh(parts: &[&PolyMesh], in_atlas: impl Fn(&PolyMesh, &Face) -> bool) -> Result<Mesh, String> {
    let mut all = Vertices::default();
    for part in parts.iter().filter(|p| !p.faces.is_empty()) {
        let mut part = (*part).clone();
        let ids: Vec<u16> = part.faces.iter().map(|f| u16::from(!in_atlas(&part, f))).collect();
        part.faces.iter_mut().zip(ids).for_each(|(f, id)| f.mat_id = id);
        part.materials = ["0", "1"].map(|name| Material { name: name.into(), ..Default::default() }).to_vec();
        let glb = crate::export::write_glb_bytes(&part, true)?;
        all.read(&glb).ok_or("cannot read back the exported part")?;
    }
    let Vertices { positions, normals, uvs, indices: [atlas, rest] } = all;
    let (inside, outside) = (atlas.len() as u32, rest.len() as u32);
    let mut mesh = Mesh::from_parts(positions, Some(normals), uvs, [atlas, rest].concat(), "0").map_err(|e| e.to_string())?;
    if outside > 0 {
        mesh.materials.push("1".into());
        mesh.submeshes[0].count = inside;
        mesh.submeshes.push(SubMesh { name: "1".into(), material: 1, start: inside, count: outside });
    }
    Ok(mesh)
}

#[derive(Default)]
struct Vertices {
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    uvs: Vec<Vec2>,
    indices: [Vec<u32>; 2],
}

impl Vertices {
    /// Add every primitive of a `.glb` just written by `write_glb_bytes`.
    fn read(&mut self, glb: &[u8]) -> Option<()> {
        let text = u32::from_le_bytes(glb.get(12..16)?.try_into().ok()?) as usize;
        let doc: Value = serde_json::from_slice(glb.get(20..20 + text)?).ok()?;
        let bin = glb.get(28 + text..)?;
        let bytes = |accessor: &Value, item: usize| {
            let a = &doc["accessors"][accessor.as_u64()? as usize];
            let v = &doc["bufferViews"][a["bufferView"].as_u64()? as usize];
            let at = |v: &Value| v["byteOffset"].as_u64().unwrap_or(0) as usize;
            let start = at(a) + at(v);
            bin.get(start..start + a["count"].as_u64()? as usize * item)
        };
        let floats = |accessor: &Value, n: usize| -> Option<Vec<f32>> {
            Some(bytes(accessor, 4 * n)?.chunks(4).map(|b| b.try_into().map_or(0.0, f32::from_le_bytes)).collect())
        };
        for prim in doc["meshes"].as_array()?.iter().flat_map(|m| m["primitives"].as_array().into_iter().flatten()) {
            let first = self.positions.len() as u32;
            let attributes = &prim["attributes"];
            self.positions.extend(floats(&attributes["POSITION"], 3)?.chunks(3).map(Vec3::from_slice));
            self.normals.extend(floats(&attributes["NORMAL"], 3)?.chunks(3).map(Vec3::from_slice));
            if let Some(uvs) = floats(&attributes["TEXCOORD_0"], 2) {
                self.uvs.extend(uvs.chunks(2).map(Vec2::from_slice));
            }
            self.uvs.resize(self.positions.len(), Vec2::ZERO);
            let wide = doc["accessors"][prim["indices"].as_u64()? as usize]["componentType"].as_u64()? == 5125;
            let width = if wide { 4 } else { 2 };
            let outside = doc["materials"][prim["material"].as_u64()? as usize]["name"] == "1";
            self.indices[usize::from(outside)].extend(bytes(&prim["indices"], width)?.chunks(width).map(|b| {
                let i = if wide { b.try_into().map_or(0, u32::from_le_bytes) } else { b.try_into().map_or(0, |b| u16::from_le_bytes(b).into()) };
                first + i
            }));
        }
        Some(())
    }
}

/// The share of the used texture area that more than one triangle of material 0 covers.
pub fn uv_overlap(mesh: &Mesh) -> f64 {
    const N: usize = 512;
    let mut hits = vec![0u8; N * N];
    let atlas = mesh.submeshes.iter().find(|s| s.material == 0).map_or(0, |s| s.count as usize);
    for t in mesh.indices[..atlas].chunks(3) {
        let [a, b, c] = [0, 1, 2].map(|k| mesh.uvs[t[k] as usize] * N as f32);
        let area = (b - a).perp_dot(c - a);
        if area.abs() < 1e-9 {
            continue;
        }
        let (lo, hi) = (a.min(b).min(c), a.max(b).max(c));
        let pixels = |lo: f32, hi: f32| (lo.max(0.0) as usize)..((hi.max(0.0) as usize + 1).min(N));
        for y in pixels(lo.y, hi.y) {
            for x in pixels(lo.x, hi.x) {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let inside = |p0: Vec2, p1: Vec2| (p1 - p0).perp_dot(p - p0) / area > 1e-6;
                if inside(a, b) && inside(b, c) && inside(c, a) {
                    hits[y * N + x] = hits[y * N + x].saturating_add(1);
                }
            }
        }
    }
    let count = |least: u8| hits.iter().filter(|h| **h >= least).count() as f64;
    count(2) / count(1).max(1.0)
}

/// Why the picked faces of a part cannot be baked into an atlas, if they cannot.
pub fn uv_problem(part: &PolyMesh, in_atlas: impl Fn(&PolyMesh, &Face) -> bool) -> Option<&'static str> {
    let mut faces = part.faces.iter().filter(|f| in_atlas(part, f)).peekable();
    let outside = |v: &f32| !(-0.001..=1.001).contains(v);
    faces.find_map(|f| match f.uvs.len() == f.verts.len() {
        false => Some("has faces without UVs: add `| unwrap()`"),
        true if f.uvs.iter().flatten().any(outside) => Some("has UVs outside 0..1, which repeat a texture: put `| unwrap()` last"),
        true => None,
    })
}
