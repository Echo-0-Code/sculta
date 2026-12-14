//! Bake sun, sky, point lights, one bounce and ambient occlusion of a whole room into one
//! texture atlas, written as a single unlit mesh. The engine then needs no lights for it.
//!
//! Lighting units follow Blender's Cycles so the numbers from the old `bake_room.py` carry over:
//! a sun of strength `s` adds `albedo * s * cos / pi`, a sky adds its radiance to every ray that
//! escapes, and a point light of `power` watts adds `albedo * power * cos / (4 pi^2 d^2)`.

use crate::bake::encode_rgb_png;
use crate::bvh::TriBvh;
use crate::uvs::unwrap_hullyeah_atlas;
use crate::{GameError, Result};
use sculta_core::export_opts::{patch_glb_json, write_glb_nodes, GlbNode};
use sculta_core::math::Vec3;
use sculta_core::{GlbOptions, Material, PolyMesh, Scene, Texture, Unit};
use std::f64::consts::PI;

#[derive(Debug, Clone, Copy)]
pub struct PointLight {
    /// Model coordinates (Z up).
    pub position: [f64; 3],
    /// Linear RGB.
    pub color: [f64; 3],
    pub power: f64,
}

#[derive(Debug, Clone)]
pub struct LightBakeOptions {
    /// Atlas width and height in texels.
    pub size: u32,
    /// Hemisphere rays per texel.
    pub samples: u32,
    /// How strongly occlusion darkens on top of the traced light, 0 to 1.
    pub ao: f64,
    /// How far occlusion looks, in model units.
    pub ao_distance: f64,
    /// Degrees about Z from -Y (the front), and degrees above the horizon.
    pub sun_azimuth: f64,
    pub sun_elevation: f64,
    /// 0 turns the sun off.
    pub sun_strength: f64,
    pub sun_color: [f64; 3],
    /// Angular diameter in degrees, which softens shadow edges.
    pub sun_angle: f64,
    pub sky_color: [f64; 3],
    pub sky_strength: f64,
    pub lights: Vec<PointLight>,
}

impl Default for LightBakeOptions {
    fn default() -> Self {
        Self {
            size: 1024,
            samples: 64,
            ao: 0.5,
            ao_distance: 1.0,
            sun_azimuth: 35.0,
            sun_elevation: 45.0,
            sun_strength: 3.0,
            sun_color: [1.0; 3],
            sun_angle: 8.0,
            sky_color: [0.6, 0.7, 0.85],
            sky_strength: 0.7,
            lights: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct LightBake {
    pub glb: Vec<u8>,
    pub png: Vec<u8>,
    pub size: u32,
    pub texels: usize,
    pub triangles: usize,
    pub charts: usize,
    /// Collider parts carried over as they were, unbaked.
    pub colliders: Vec<String>,
}

fn is_collider(name: &str) -> bool {
    ["-col", "-colonly", "-convcolonly", "_col", "_colonly", "_convcolonly"]
        .iter()
        .any(|s| name.ends_with(s))
}

/// Bake every part of a scene (instances included).
pub fn bake_light_scene(scene: &Scene, opts: &LightBakeOptions) -> Result<LightBake> {
    let mut visible = Vec::new();
    let mut colliders = Vec::new();
    for node in scene.placed_nodes() {
        let mesh = node.world_mesh().into_owned();
        if is_collider(node.name) {
            colliders.push((node.name.to_string(), mesh));
        } else {
            visible.push(mesh);
        }
    }
    let mut parts = visible.into_iter();
    let mut merged = parts
        .next()
        .ok_or_else(|| GameError::InvalidGeometry("no meshes to bake".into()))?;
    for part in parts {
        merged.append_mesh(&part);
    }
    bake_light(&merged, &colliders, scene.unit, opts)
}

/// Radius of a point light in metres.
const LIGHT_RADIUS: f64 = 0.08;
const SUN_RAYS: u32 = 16;
const SUN_TURNS: u32 = 16;

struct Surface {
    normal: Vec3,
    /// Linear.
    albedo: [f64; 3],
    emission: [f64; 3],
    double_sided: bool,
}

struct Tracer<'a> {
    bvh: TriBvh,
    surfaces: Vec<Surface>,
    opts: &'a LightBakeOptions,
    sun_dirs: Vec<Vec3>,
    sky: [f64; 3],
    bias: f64,
    far: f64,
    meters: f64,
}

fn linear(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb(c: f64) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0).round() as u8
}

fn basis(n: Vec3) -> (Vec3, Vec3) {
    let other = if n.z.abs() < 0.9 { Vec3::new(0.0, 0.0, 1.0) } else { Vec3::new(1.0, 0.0, 0.0) };
    let t = other.cross(n).normalized();
    (t, n.cross(t))
}

/// Point `i` of `n` spread evenly over the unit disk, turned by `turn` radians.
fn disk(i: u32, n: u32, turn: f64) -> (f64, f64) {
    let r = ((f64::from(i) + 0.5) / f64::from(n)).sqrt();
    let a = f64::from(i) * 2.399_963_229_728_653 + turn;
    (r * a.cos(), r * a.sin())
}

impl Tracer<'_> {
    /// Whether `target` is in sight. Glowing surfaces do not block, so a light can sit inside
    /// or against the bulb that represents it.
    fn visible(&self, origin: Vec3, target: Vec3) -> bool {
        let to = target - origin;
        let dist = to.len().max(1e-9);
        let dir = to * (1.0 / dist);
        let mut from = 0.0;
        while let Some((t, tri)) = self.bvh.first_hit(origin, dir, from, dist - self.bias) {
            if self.surfaces[tri].emission.iter().all(|&e| e <= 0.0) {
                return false;
            }
            from = t + self.bias;
        }
        true
    }

    /// Light from the sun and point lights arriving at `p`, per unit albedo. `turn` rotates the
    /// sample pattern so neighbouring texels do not share one.
    fn direct(&self, p: Vec3, n: Vec3, sun_dirs: &[Vec3], turn: f64) -> [f64; 3] {
        let origin = p + n * self.bias;
        let mut out = [0.0; 3];
        if self.opts.sun_strength > 0.0 {
            let mut lit = 0.0;
            for d in sun_dirs {
                let cos = n.dot(*d);
                if cos > 0.0 && !self.bvh.any_hit(origin, *d, 0.0, self.far) {
                    lit += cos;
                }
            }
            let k = self.opts.sun_strength / PI * lit / sun_dirs.len() as f64;
            for c in 0..3 {
                out[c] += self.opts.sun_color[c] * k;
            }
        }
        for light in &self.opts.lights {
            let centre = Vec3::from_array(light.position);
            let to = centre - p;
            let dist = to.len().max(1e-6);
            let cos = n.dot(to * (1.0 / dist));
            if cos <= 0.0 {
                continue;
            }
            // A light has a size, which softens the edge of its shadows.
            let (t, b) = basis(to * (1.0 / dist));
            let radius = LIGHT_RADIUS / self.meters;
            let seen = (0..sun_dirs.len().min(SUN_RAYS as usize))
                .filter(|&i| {
                    let (x, y) = disk(i as u32, SUN_RAYS, turn);
                    let target = if sun_dirs.len() == 1 { centre } else { centre + (t * x + b * y) * radius };
                    self.visible(origin, target)
                })
                .count();
            // Keep a light that sits on a surface from blowing up.
            let metres = (dist * self.meters).max(0.05);
            let rays = sun_dirs.len().min(SUN_RAYS as usize) as f64;
            let k = light.power * cos / (4.0 * PI * PI * metres * metres) * seen as f64 / rays;
            for c in 0..3 {
                out[c] += light.color[c] * k;
            }
        }
        out
    }

    /// Outgoing linear colour of a surface point.
    fn shade(&self, p: Vec3, n: Vec3, surface: &Surface, seed: u32) -> [f64; 3] {
        let turn = f64::from(seed.wrapping_mul(2_654_435_761) >> 8) / f64::from(1u32 << 24) * 2.0 * PI;
        let (t, b) = basis(n);
        let origin = p + n * self.bias;
        let set = 1 + (seed.wrapping_mul(2_246_822_519) >> 16) as usize % SUN_TURNS as usize * SUN_RAYS as usize;
        let soft = self.sun_dirs.get(set..set + SUN_RAYS as usize).unwrap_or(&self.sun_dirs);
        let mut gathered = self.direct(p, n, soft, turn);
        let samples = self.opts.samples.max(1);
        let mut bounce = [0.0; 3];
        let mut blocked = 0.0;
        for i in 0..samples {
            // Cosine-weighted: the average of incoming radiance is the diffuse response.
            let (x, y) = disk(i, samples, turn);
            let dir = t * x + b * y + n * (1.0 - x * x - y * y).max(0.0).sqrt();
            match self.bvh.first_hit(origin, dir, 0.0, self.far) {
                None => {
                    for c in 0..3 {
                        bounce[c] += self.sky[c];
                    }
                }
                Some((dist, tri)) => {
                    // Fades out with distance, so there is no edge where occlusion stops.
                    blocked += (1.0 - dist / self.opts.ao_distance.max(1e-9)).max(0.0);
                    let hit = &self.surfaces[tri];
                    let facing = hit.normal.dot(dir) < 0.0;
                    if !facing && !hit.double_sided {
                        continue;
                    }
                    let normal = if facing { hit.normal } else { hit.normal * -1.0 };
                    let lit = self.direct(origin + dir * dist, normal, &self.sun_dirs[..1], turn);
                    for c in 0..3 {
                        bounce[c] += hit.albedo[c] * lit[c] + hit.emission[c];
                    }
                }
            }
        }
        let open = 1.0 - self.opts.ao.clamp(0.0, 1.0) * blocked / f64::from(samples);
        for c in 0..3 {
            gathered[c] += bounce[c] / f64::from(samples);
            gathered[c] = surface.albedo[c] * gathered[c] * open + surface.emission[c];
        }
        gathered
    }
}

struct Texel {
    index: usize,
    point: Vec3,
    normal: Vec3,
    tri: usize,
}

type Corners = Vec<(usize, [usize; 3])>;

/// The scene's triangles ready for ray casting, and the face corners behind each one.
fn tracer<'a>(mesh: &PolyMesh, unit: Unit, opts: &'a LightBakeOptions) -> (Tracer<'a>, Corners) {
    let diag = mesh.aabb().size().len().max(1e-6);
    let mut surfaces = Vec::new();
    let mut corners: Vec<(usize, [usize; 3])> = Vec::new();
    for (fi, face) in mesh.faces.iter().enumerate() {
        let material = mesh.materials.get(face.mat_id as usize).cloned().unwrap_or_default();
        for tri in mesh.triangulate_face_corners(fi) {
            let [a, b, c] = tri.map(|k| mesh.verts[face.verts[k]]);
            let emission = std::array::from_fn(|i| {
                linear(f64::from(material.emissive[i])) * f64::from(material.emissive_strength)
            });
            surfaces.push(Surface {
                normal: (b - a).cross(c - a).normalized(),
                albedo: std::array::from_fn(|i| linear(f64::from(material.color[i]))),
                emission,
                double_sided: material.double_sided,
            });
            corners.push((fi, tri));
        }
    }

    let (el, az) = (opts.sun_elevation.to_radians(), opts.sun_azimuth.to_radians());
    let sun = Vec3::new(el.cos() * az.sin(), -el.cos() * az.cos(), el.sin());
    let (st, sb) = basis(sun);
    let spread = (opts.sun_angle.to_radians() * 0.5).tan();
    // One sharp direction for bounce light, then soft-shadow sets turned against each other so
    // penumbrae come out as fine noise rather than stacked copies of the shadow.
    let mut sun_dirs = vec![sun];
    for turn in 0..SUN_TURNS {
        let turn_by = f64::from(turn) * 2.0 * PI / f64::from(SUN_TURNS);
        sun_dirs.extend((0..SUN_RAYS).map(|i| {
            let (x, y) = disk(i, SUN_RAYS, turn_by);
            (sun + (st * x + sb * y) * spread).normalized()
        }));
    }

    let tracer = Tracer {
        bvh: TriBvh::from_polymesh(mesh),
        surfaces,
        opts,
        sun_dirs,
        sky: std::array::from_fn(|i| opts.sky_color[i] * opts.sky_strength),
        bias: diag * 1e-5,
        far: diag * 4.0,
        meters: unit.meters_per_unit(),
    };

    (tracer, corners)
}

/// Bake one mesh. `colliders` are written beside it unchanged.
pub fn bake_light(
    mesh: &PolyMesh,
    colliders: &[(String, PolyMesh)],
    unit: Unit,
    opts: &LightBakeOptions,
) -> Result<LightBake> {
    if mesh.faces.is_empty() {
        return Err(GameError::InvalidGeometry("no faces to bake".into()));
    }
    if !(64..=4096).contains(&opts.size) {
        return Err(GameError::InvalidOption("size must be 64 to 4096".into()));
    }
    if !(1..=1024).contains(&opts.samples) {
        return Err(GameError::InvalidOption("samples must be 1 to 1024".into()));
    }
    let size = opts.size as usize;
    let (uvs, report) = unwrap_hullyeah_atlas(mesh, 66.0, opts.size, 4.0);
    let (tracer, corners) = tracer(mesh, unit, opts);

    // Which surface point each texel stands for.
    let mut texels = Vec::new();
    let mut filled = vec![false; size * size];
    for (ti, &(fi, tri)) in corners.iter().enumerate() {
        let uv = tri.map(|k| {
            let [u, v] = uvs[fi][k];
            (f64::from(u) * size as f64, (1.0 - f64::from(v)) * size as f64)
        });
        let p = tri.map(|k| mesh.verts[mesh.faces[fi].verts[k]]);
        let area = (uv[1].0 - uv[0].0) * (uv[2].1 - uv[0].1) - (uv[1].1 - uv[0].1) * (uv[2].0 - uv[0].0);
        if area.abs() < 1e-9 {
            continue;
        }
        let span = |values: [f64; 3]| {
            let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            (lo.floor().max(0.0) as usize, (hi.ceil().max(0.0) as usize).min(size - 1))
        };
        let (x0, x1) = span(uv.map(|c| c.0));
        let (y0, y1) = span(uv.map(|c| c.1));
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (cx, cy) = (x as f64 + 0.5, y as f64 + 0.5);
                let w = |a: (f64, f64), b: (f64, f64)| ((a.0 - cx) * (b.1 - cy) - (a.1 - cy) * (b.0 - cx)) / area;
                let (w0, w1) = (w(uv[1], uv[2]), w(uv[2], uv[0]));
                let w2 = 1.0 - w0 - w1;
                let index = y * size + x;
                if w0 < -1e-6 || w1 < -1e-6 || w2 < -1e-6 || filled[index] {
                    continue;
                }
                filled[index] = true;
                texels.push(Texel {
                    index,
                    point: p[0] * w0 + p[1] * w1 + p[2] * w2,
                    normal: tracer.surfaces[ti].normal,
                    tri: ti,
                });
            }
        }
    }

    let threads = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    let chunk = texels.len().div_ceil(threads).max(1);
    let mut colors = vec![[0.0f64; 3]; texels.len()];
    std::thread::scope(|s| {
        for (work, out) in texels.chunks(chunk).zip(colors.chunks_mut(chunk)) {
            let tracer = &tracer;
            s.spawn(move || {
                for (t, o) in work.iter().zip(out) {
                    *o = tracer.shade(t.point, t.normal, &tracer.surfaces[t.tri], t.index as u32);
                }
            });
        }
    });

    let mut rgb = vec![0u8; size * size * 3];
    for (t, c) in texels.iter().zip(&colors) {
        rgb[t.index * 3..t.index * 3 + 3].copy_from_slice(&c.map(srgb));
    }
    dilate(size, &mut filled, &mut rgb, 8);
    let png = encode_rgb_png(opts.size, opts.size, &rgb);

    let mut baked = mesh.clone();
    for (face, uv) in baked.faces.iter_mut().zip(uvs) {
        face.uvs = uv;
        face.mat_id = 0;
    }
    baked.materials = vec![Material {
        name: "baked".into(),
        color: [1.0; 4],
        metallic: 0.0,
        roughness: 1.0,
        base_color_tex: Some(Texture {
            name: "baked".into(),
            mime: "image/png",
            data: png.clone().into(),
            sampler: [0; 4],
        }),
        ..Material::default()
    }];
    let mut nodes = vec![GlbNode { name: "baked", mesh: &baked, translation: [0.0; 3], extras: None }];
    nodes.extend(colliders.iter().map(|(name, mesh)| GlbNode {
        name,
        mesh,
        translation: [0.0; 3],
        extras: None,
    }));
    let glb = write_glb_nodes(&nodes, &GlbOptions::new(true, unit)).map_err(GameError::InvalidGeometry)?;
    let glb = patch_glb_json(&glb, |root| {
        for material in root["materials"].as_array_mut().into_iter().flatten() {
            if material["name"] == "baked" {
                material["extensions"]["KHR_materials_unlit"] = serde_json::json!({});
            }
        }
        let used = &mut root["extensionsUsed"];
        if !used.is_array() {
            *used = serde_json::json!([]);
        }
        if let Some(list) = used.as_array_mut() {
            list.push(serde_json::json!("KHR_materials_unlit"));
        }
    })
    .map_err(GameError::InvalidGeometry)?;

    Ok(LightBake {
        glb,
        png,
        size: opts.size,
        texels: texels.len(),
        triangles: corners.len(),
        charts: report.chart_count,
        colliders: colliders.iter().map(|(n, _)| n.clone()).collect(),
    })
}

/// Grow the charts into their gutters so filtering and mipmaps never pick up black.
fn dilate(size: usize, filled: &mut [bool], rgb: &mut [u8], passes: usize) {
    for _ in 0..passes {
        let before = filled.to_vec();
        for y in 0..size {
            for x in 0..size {
                let index = y * size + x;
                if before[index] {
                    continue;
                }
                let mut sum = [0u32; 3];
                let mut count = 0;
                for ny in y.saturating_sub(1)..=(y + 1).min(size - 1) {
                    for nx in x.saturating_sub(1)..=(x + 1).min(size - 1) {
                        let n = ny * size + nx;
                        if before[n] {
                            for c in 0..3 {
                                sum[c] += u32::from(rgb[n * 3 + c]);
                            }
                            count += 1;
                        }
                    }
                }
                if count > 0 {
                    for c in 0..3 {
                        rgb[index * 3 + c] = (sum[c] / count) as u8;
                    }
                    filled[index] = true;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sculta_lang::{eval_script, Dialect};

    fn room(src: &str) -> Scene {
        let mut scene = Scene::new();
        eval_script(&mut scene, Dialect::Pipe, src).unwrap();
        scene
    }

    fn quick() -> LightBakeOptions {
        LightBakeOptions { size: 128, samples: 16, ..LightBakeOptions::default() }
    }

    #[test]
    fn output_is_one_unlit_textured_mesh_and_keeps_colliders() {
        let scene = room("floor = box(4,4,0.2)\ncrate = box(1,1,1, at=(0,0,0.6))\nfloor_col = box(4,4,0.2)");
        let out = bake_light_scene(&scene, &quick()).unwrap();
        assert_eq!(out.colliders, ["floor_col"]);
        assert!(out.texels > 1000);
        let len = u32::from_le_bytes(out.glb[12..16].try_into().unwrap()) as usize;
        let json: serde_json::Value = serde_json::from_slice(&out.glb[20..20 + len]).unwrap();
        assert_eq!(json["meshes"].as_array().unwrap().len(), 2);
        assert_eq!(json["images"].as_array().unwrap().len(), 1);
        assert_eq!(json["extensionsUsed"], serde_json::json!(["KHR_materials_unlit"]));
    }

    /// Brightness of the middle of the floor's top face.
    fn floor_top(src: &str, opts: &LightBakeOptions) -> f64 {
        let scene = room(src);
        let mut parts = scene.placed_nodes().map(|n| n.world_mesh().into_owned());
        let mut mesh = parts.next().unwrap();
        for part in parts {
            mesh.append_mesh(&part);
        }
        let (tracer, _) = tracer(&mesh, scene.unit, opts);
        let up = Vec3::new(0.0, 0.0, 1.0);
        let surface = Surface { normal: up, albedo: [0.5; 3], emission: [0.0; 3], double_sided: false };
        tracer.shade(Vec3::new(0.0, 0.0, 0.1), up, &surface, 7)[0]
    }

    #[test]
    fn a_roof_darkens_and_a_lamp_lights_what_is_under_it() {
        let opts = quick();
        let open = floor_top("floor = box(4,4,0.2)", &opts);
        let room_src = "floor = box(4,4,0.2)\nroof = box(8,8,0.2, at=(0,0,1.2))";
        let roofed = floor_top(room_src, &opts);
        assert!(roofed < open * 0.5, "open {open} roofed {roofed}");
        let lamp = LightBakeOptions {
            lights: vec![PointLight { position: [0.0, 0.0, 0.8], color: [1.0; 3], power: 40.0 }],
            ..quick()
        };
        let bright = floor_top(room_src, &lamp);
        assert!(bright > roofed + 0.2);
        // A glowing bulb around the light must not black it out.
        let bulb = format!("{room_src}\nbulb = sphere(0.2) | move(0, 0, 0.8) | mat(\"bulb\", color=(1, 1, 1), emissive=(1, 1, 1))");
        assert!(floor_top(&bulb, &lamp) > bright * 0.8);
    }
}
