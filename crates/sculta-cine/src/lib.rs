//! Render animated shots from Sculta models: load once, then render every frame
//! of a camera track (with keyed part transforms) in one process.
//!
//! The renderer is a CPU visibility-buffer rasteriser: each frame first records,
//! per pixel, the nearest triangle and its barycentrics, then shades each pixel
//! once. Frames render in parallel on all cores.

pub mod atmos;
pub mod light;
pub mod math;
pub mod post;
pub mod shot;
pub mod sky;
pub mod tex;

use math::{add, cross, dot, norm, scale, sub, Xform, V3};
use sculta_core::mesh::PolyMesh;
use shot::Shot;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

/// One shaded material, in linear RGB.
#[derive(Clone, Debug)]
pub struct Mat {
    pub name: String,
    pub base: V3,
    pub alpha: f32,
    pub metallic: f32,
    pub roughness: f32,
    pub emissive: V3,
    pub double_sided: bool,
    pub maps: Option<std::sync::Arc<tex::PbrMaps>>,
    pub procedural: Option<shot::Procedural>,
    pub fade: Option<shot::Fade>,
}

impl Mat {
    /// Drawn in the sorted, blended pass rather than the opaque one.
    pub fn is_translucent(&self) -> bool {
        self.alpha < 0.995 || self.fade.is_some()
    }
}

/// A part ready to draw: unwelded corners (3 per triangle) in model space.
pub struct Part {
    pub name: String,
    pub group: Option<String>,
    pub pos: Vec<V3>,
    pub nrm: Vec<V3>,
    pub uv: Vec<[f32; 2]>,
    /// Per triangle: unit tangent along +U, with the bitangent's handedness in the sign of `tan_w`.
    pub tan: Vec<V3>,
    pub tan_w: Vec<f32>,
    /// Per triangle: UV units per metre (for picking a mip level).
    pub uv_density: Vec<f32>,
    /// Material index per triangle, into `Scene::mats`.
    pub tri_mat: Vec<u32>,
    pub center: V3,
    pub radius: f32,
    /// Model-space bounds.
    pub lo: V3,
    pub hi: V3,
}

pub struct Scene {
    pub parts: Vec<Part>,
    pub mats: Vec<Mat>,
    pub sky: sky::Sky,
}

pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn to_v3(p: sculta_core::math::Vec3) -> V3 {
    [p.x as f32, p.y as f32, p.z as f32]
}

impl Scene {
    pub fn new() -> Self {
        Scene { parts: Vec::new(), mats: Vec::new(), sky: sky::Sky::flat([0.0; 3]) }
    }

    /// Add a mesh as a part. Smooth corner normals follow the mesh's `smooth_angle_deg`.
    pub fn add_mesh(&mut self, name: &str, group: Option<String>, mesh: &PolyMesh) {
        let mat_base = self.mats.len() as u32;
        for m in &mesh.materials {
            let em = m.emissive_strength.max(0.0);
            self.mats.push(Mat {
                name: m.name.clone(),
                base: [m.color[0], m.color[1], m.color[2]].map(srgb_to_linear),
                alpha: m.color[3].clamp(0.0, 1.0),
                metallic: m.metallic,
                roughness: m.roughness,
                emissive: m.emissive.map(|c| srgb_to_linear(c) * em),
                double_sided: m.double_sided,
                maps: None,
                procedural: None,
                fade: None,
            });
        }
        if mesh.materials.is_empty() {
            self.mats.push(Mat {
                name: "default".into(),
                base: [0.6, 0.62, 0.66],
                alpha: 1.0,
                metallic: 0.0,
                roughness: 0.6,
                emissive: [0.0; 3],
                double_sided: false,
                maps: None,
                procedural: None,
                fade: None,
            });
        }
        let nmat = mesh.materials.len().max(1) as u32;
        let corner = mesh.smooth_angle_deg.map(|_| mesh.compute_corner_normals_flat());
        let mut part = Part {
            name: name.to_string(),
            group,
            pos: Vec::new(),
            nrm: Vec::new(),
            uv: Vec::new(),
            tan: Vec::new(),
            tan_w: Vec::new(),
            uv_density: Vec::new(),
            tri_mat: Vec::new(),
            center: [0.0; 3],
            radius: 0.0,
            lo: [0.0; 3],
            hi: [0.0; 3],
        };
        for (fi, f) in mesh.faces.iter().enumerate() {
            let fnrm = to_v3(mesh.face_normal(fi));
            if dot(fnrm, fnrm) < 1e-20 {
                continue;
            }
            let has_uv = f.uvs.len() == f.verts.len();
            for c in mesh.triangulate_face_corners(fi) {
                for &ci in &c {
                    part.pos.push(to_v3(mesh.verts[f.verts[ci]]));
                    let n = corner.as_ref().map_or(fnrm, |(all, off)| to_v3(all[off[fi] + ci]));
                    part.nrm.push(n);
                    part.uv.push(if has_uv { f.uvs[ci] } else { [0.0; 2] });
                }
                part.tri_mat.push(mat_base + (f.mat_id as u32).min(nmat - 1));
                let k = part.pos.len() - 3;
                let (t, w, d) = tri_tangent(&part.pos[k..k + 3], &part.uv[k..k + 3], fnrm);
                part.tan.push(t);
                part.tan_w.push(w);
                part.uv_density.push(d);
            }
        }
        if part.pos.is_empty() {
            return;
        }
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for p in &part.pos {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        part.center = scale(add(lo, hi), 0.5);
        part.lo = lo;
        part.hi = hi;
        part.radius = math::len(sub(hi, part.center));
        self.parts.push(part);
    }
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

/// Tangent along +U, bitangent handedness and UV density of one triangle.
fn tri_tangent(p: &[V3], uv: &[[f32; 2]], n: V3) -> (V3, f32, f32) {
    let (e1, e2) = (sub(p[1], p[0]), sub(p[2], p[0]));
    let (du1, dv1) = (uv[1][0] - uv[0][0], uv[1][1] - uv[0][1]);
    let (du2, dv2) = (uv[2][0] - uv[0][0], uv[2][1] - uv[0][1]);
    let det = du1 * dv2 - du2 * dv1;
    let area = math::len(cross(e1, e2));
    let density = if area > 1e-12 { (det.abs() / area).sqrt() } else { 0.0 };
    if det.abs() < 1e-12 {
        let helper = if n[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] };
        return (norm(cross(helper, n)), 1.0, density);
    }
    let r = 1.0 / det;
    let t = scale(sub(scale(e1, dv2), scale(e2, dv1)), r);
    let b = scale(sub(scale(e2, du1), scale(e1, du2)), r);
    // Gram-Schmidt against the face normal.
    let t = norm(sub(t, scale(n, dot(n, t))));
    let w = if dot(cross(n, t), b) < 0.0 { -1.0 } else { 1.0 };
    (t, w, density)
}

fn seg_dist(p: V3, a: V3, b: V3) -> f32 {
    let ab = sub(b, a);
    let t = (dot(sub(p, a), ab) / dot(ab, ab).max(1e-12)).clamp(0.0, 1.0);
    math::len(sub(p, add(a, scale(ab, t))))
}

/// Load every model the shot names (relative to `root`) and apply its cull rules.
pub fn load_scene(shot: &Shot, root: &Path) -> Result<Scene, String> {
    let mut scene = Scene::new();
    let bg = shot.background.map(srgb_to_linear);
    scene.sky = match &shot.world {
        Some(w) => sky::Sky::build(w, bg, root, shot.frames[0] as f32)?,
        None => sky::Sky::flat(bg),
    };
    for m in &shot.models {
        let path = root.join(&m.glb);
        let parts = sculta_core::import::read_glb_parts_file(&path, None)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let first_mat = scene.mats.len();
        for (name, mesh) in parts {
            scene.add_mesh(&name, m.group.clone(), &mesh);
        }
        if let Some(t) = &m.textures {
            let dir = root.join(&t.dir);
            let mut cache: std::collections::BTreeMap<String, Option<std::sync::Arc<tex::PbrMaps>>> = Default::default();
            for mat in &mut scene.mats[first_mat..] {
                if t.skip.contains(&mat.name) {
                    continue;
                }
                if !cache.contains_key(&mat.name) {
                    let maps = tex::PbrMaps::load(&dir, &t.pattern, &mat.name, t.ao)?.map(std::sync::Arc::new);
                    cache.insert(mat.name.clone(), maps);
                }
                mat.maps = cache[&mat.name].clone();
            }
        }
    }
    for mat in &mut scene.mats {
        if let Some(o) = shot.materials.get(&mat.name) {
            if let Some(c) = &o.color {
                mat.base = c.at(shot.frames[0] as f32).map(srgb_to_linear);
            }
            if let Some(r) = o.roughness {
                mat.roughness = r;
            }
            if let Some(v) = o.metallic {
                mat.metallic = v;
            }
            mat.procedural = o.procedural.clone();
            mat.fade = o.fade.clone();
            if let Some(a) = o.alpha {
                mat.alpha = a;
            }
            if let Some(e) = o.emissive {
                mat.emissive = scale(e, o.emissive_strength.unwrap_or(1.0));
            }
        }
    }
    for part in &mut scene.parts {
        let Some(pr) = part.tri_mat.first().and_then(|&m| scene.mats[m as usize].procedural.as_ref()) else { continue };
        if pr.displace > 0.0 {
            displace(part, pr);
        }
    }
    scene.parts.retain(|p| {
        !shot.cull.iter().any(|c| {
            p.name.starts_with(&c.prefix) && c.segments.iter().any(|s| seg_dist(p.center, s[0], s[1]) < c.radius)
        })
    });
    Ok(scene)
}

/// A camera resolved for one frame.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub eye: V3,
    pub right: V3,
    pub up: V3,
    pub fwd: V3,
    /// Focal length in pixels.
    pub focal: f32,
    pub near: f32,
    pub far: f32,
    /// Principal point in pixels (the image centre, plus any sub-pixel jitter).
    pub cx: f32,
    pub cy: f32,
}

pub fn view_at(shot: &Shot, f: i32) -> View {
    view_at_time(shot, f, f as f32, [0.0; 2])
}

/// The camera of cut `f` at (possibly fractional) time `ff`, with a sub-pixel `jitter`.
pub fn view_at_time(shot: &Shot, f: i32, ff: f32, jitter: [f32; 2]) -> View {
    let cam = shot.camera_at(f);
    let parent = cam.parent.as_ref().map(|g| shot.group_xform(g, ff));
    let place = |p: V3| parent.as_ref().map_or(p, |x| x.point(p));
    let eye = place(cam.eye.at(ff));
    let target = match (&cam.target, &cam.target_group) {
        (Some(t), _) => place(t.at(ff)),
        (None, Some(g)) => shot.group_xform(g, ff).t,
        (None, None) => add(eye, [1.0, 0.0, 0.0]),
    };
    let fwd = norm(sub(target, eye));
    let mut right = cross(fwd, cam.up);
    if dot(right, right) < 1e-12 {
        right = cross(fwd, [0.0, 1.0, 0.0]);
    }
    let right = norm(right);
    let up = cross(right, fwd);
    let (w, h) = (shot.width as f32, shot.height as f32);
    let focal = match (cam.lens, cam.fov_y) {
        (Some(lens), _) => lens / 36.0 * w.max(h),
        (None, Some(a)) => 0.5 * h / (a.to_radians() * 0.5).tan(),
        _ => h,
    };
    View { eye, right, up, fwd, focal, near: cam.clip[0], far: cam.clip[1], cx: 0.5 * w + jitter[0], cy: 0.5 * h + jitter[1] }
}

/// Per-thread frame buffers.
struct Target {
    w: usize,
    h: usize,
    /// Reciprocal view depth; 0 is empty.
    inv_z: Vec<f32>,
    /// Global triangle index + 1; 0 is background.
    id: Vec<u32>,
    bary: Vec<[f32; 2]>,
    /// Scratch: view-space corners of the part being drawn.
    vs: Vec<V3>,
    /// Linear HDR colour.
    hdr: Vec<V3>,
    rgb: Vec<u8>,
    shadow_bufs: Vec<Vec<f32>>,
    bloom: Vec<Vec<V3>>,
    /// Ambient visibility per pixel.
    ao: Vec<f32>,
    dof: Vec<V3>,
    accum: Vec<V3>,
    /// Translucent triangles of the current sample: view depth, part, triangle.
    translucent: Vec<(f32, u32, u32)>,
}

impl Target {
    fn new(w: usize, h: usize) -> Self {
        Target {
            w,
            h,
            inv_z: vec![0.0; w * h],
            id: vec![0; w * h],
            bary: vec![[0.0; 2]; w * h],
            vs: Vec::new(),
            hdr: vec![[0.0; 3]; w * h],
            rgb: vec![0; w * h * 3],
            shadow_bufs: Vec::new(),
            bloom: Vec::new(),
            ao: Vec::new(),
            dof: Vec::new(),
            accum: Vec::new(),
            translucent: Vec::new(),
        }
    }
}

/// A clip-space corner: view position plus barycentrics in the source triangle.
#[derive(Clone, Copy)]
#[doc(hidden)]
pub struct Cv {
    p: V3,
    b: V3,
}

/// Everything a frame needs that does not change between frames.
/// What changes over a shot besides geometry, resolved for one frame.
pub struct Look {
    /// Per part: its group's opacity (`visible` x `alpha`).
    pub alpha: Vec<f32>,
    /// Per material: linear base colour.
    pub base: Vec<V3>,
    /// Multiplies the sky.
    pub tint: V3,
    pub ambient: V3,
    pub exposure: f32,
    fog: Option<atmos::FrameFog>,
}

pub struct Renderer<'a> {
    pub shot: &'a Shot,
    pub scene: &'a Scene,
    /// First global triangle index of each part.
    tri_base: Vec<u32>,
}

impl<'a> Renderer<'a> {
    pub fn new(shot: &'a Shot, scene: &'a Scene) -> Self {
        let mut tri_base = Vec::with_capacity(scene.parts.len());
        let mut n = 0u32;
        for p in &scene.parts {
            tri_base.push(n);
            n += p.tri_mat.len() as u32;
        }
        Renderer { shot, scene, tri_base }
    }

    /// Keyed group opacity, material colours, sky tint, ambient and exposure at frame `f`.
    pub fn look_at(&self, f: f32) -> Look {
        let shot = self.shot;
        let mut cache: std::collections::BTreeMap<&str, f32> = Default::default();
        let alpha = self
            .scene
            .parts
            .iter()
            .map(|p| match &p.group {
                None => 1.0,
                Some(g) => *cache.entry(g.as_str()).or_insert_with(|| shot.group_alpha(g, f)),
            })
            .collect();
        let base = self
            .scene
            .mats
            .iter()
            .map(|m| match shot.materials.get(&m.name).and_then(|o| o.color.as_ref()) {
                Some(c) if c.is_keyed() => c.at(f).map(srgb_to_linear),
                _ => m.base,
            })
            .collect();
        let f0 = shot.frames[0] as f32;
        let world = shot.world.as_ref();
        let tint = match world.and_then(|w| w.color.as_ref()) {
            Some(c) if c.is_keyed() => {
                let (a, b) = (c.at(f0).map(srgb_to_linear), c.at(f).map(srgb_to_linear));
                [0, 1, 2].map(|k| if a[k] > 1e-6 { b[k] / a[k] } else { 1.0 })
            }
            _ => [1.0; 3],
        };
        let ambient = match world.and_then(|w| w.ambient.as_ref()) {
            Some(a) => a.at(f),
            None => math::mul(self.scene.sky.ambient, tint),
        };
        let fog = shot.fog.as_ref().map(|g| atmos::FrameFog::new(g, f));
        Look { alpha, base, tint, ambient, exposure: shot.post.exposure.at(f), fog }
    }

    fn part_xforms(&self, f: f32) -> Vec<Xform> {
        let mut cache: std::collections::BTreeMap<&str, Xform> = Default::default();
        self.scene
            .parts
            .iter()
            .map(|p| match &p.group {
                None => Xform::IDENTITY,
                Some(g) => *cache.entry(g.as_str()).or_insert_with(|| self.shot.group_xform(g, f)),
            })
            .collect()
    }

    /// Render frame `f` into `t.rgb` (8-bit sRGB).
    /// Render frame `f`: `samples` jittered sub-frames spread over the shutter, averaged in HDR.
    fn render_into(&self, f: i32, t: &mut Target) {
        let n = self.shot.samples.max(1);
        // Lights and shadow maps once per frame, at the frame's own time.
        let view = view_at(self.shot, f);
        let xf = self.part_xforms(f as f32);
        let tan = [0.5 * t.w as f32 / view.focal, 0.5 * t.h as f32 / view.focal];
        let mut bufs = std::mem::take(&mut t.shadow_bufs);
        let look = self.look_at(f as f32);
        let lights = light::frame_lights(self.shot, self.scene, &view, &xf, &look.alpha, f as f32, tan, &mut bufs);
        if n == 1 {
            self.render_sample(f, f as f32, [0.0; 2], &lights, &look, t);
        } else {
            t.accum.clear();
            t.accum.resize(t.w * t.h, [0.0; 3]);
            for k in 0..n {
                let time = f as f32 + self.shot.shutter * ((k as f32 + 0.5) / n as f32 - 0.5);
                let jitter = [halton(k + 1, 2) - 0.5, halton(k + 1, 3) - 0.5];
                self.render_sample(f, time, jitter, &lights, &look, t);
                for (a, c) in t.accum.iter_mut().zip(&t.hdr) {
                    *a = add(*a, *c);
                }
            }
            let inv = 1.0 / n as f32;
            for (c, a) in t.hdr.iter_mut().zip(&t.accum) {
                *c = scale(*a, inv);
            }
        }
        light::recycle(lights, &mut bufs);
        t.shadow_bufs = bufs;
        let cam = self.shot.camera_at(f);
        if let (Some(focus), Some(aperture)) = (&cam.focus, &cam.aperture) {
            // Depth is the last sub-frame's, within a pixel of the average.
            atmos::depth_of_field(&mut t.hdr, &t.inv_z, t.w, t.h, view.focal, focus.at(f as f32), aperture.at(f as f32), &mut t.dof);
        }
        self.resolve(t, look.exposure);
    }

    fn render_sample(&self, f: i32, time: f32, jitter: [f32; 2], lights: &[light::FrameLight], look: &Look, t: &mut Target) {
        let view = view_at_time(self.shot, f, time, jitter);
        let xf = self.part_xforms(time);
        t.inv_z.fill(0.0);
        t.id.fill(0);
        t.translucent.clear();
        let (cx, cy) = (view.cx, view.cy);
        let tan_x = 0.5 * t.w as f32 / view.focal;
        let tan_y = 0.5 * t.h as f32 / view.focal;
        for (pi, part) in self.scene.parts.iter().enumerate() {
            let x = &xf[pi];
            let faded = look.alpha[pi] < 0.995;
            if look.alpha[pi] <= 1e-4 || x.scale <= 0.0 {
                continue;
            }
            // Bounding-sphere frustum test.
            let c = sub(x.point(part.center), view.eye);
            let r = part.radius * x.scale;
            let (vx, vy, vz) = (dot(c, view.right), dot(c, view.up), dot(c, view.fwd));
            if vz + r < view.near || vz - r > view.far {
                continue;
            }
            let sx = (1.0 + tan_x * tan_x).sqrt();
            let sy = (1.0 + tan_y * tan_y).sqrt();
            if vx.abs() - tan_x * vz > r * sx || vy.abs() - tan_y * vz > r * sy {
                continue;
            }
            let mut vs = std::mem::take(&mut t.vs);
            vs.clear();
            vs.extend(part.pos.iter().map(|&p| {
                let d = sub(x.point(p), view.eye);
                [dot(d, view.right), dot(d, view.up), dot(d, view.fwd)]
            }));
            let base = self.tri_base[pi];
            for ti in 0..part.tri_mat.len() {
                let mat = &self.scene.mats[part.tri_mat[ti] as usize];
                let ds = mat.double_sided;
                let tri = [vs[3 * ti], vs[3 * ti + 1], vs[3 * ti + 2]];
                if tri.iter().all(|p| p[2] < view.near) || tri.iter().all(|p| p[2] > view.far) {
                    continue;
                }
                if faded || mat.is_translucent() {
                    let depth = (tri[0][2] + tri[1][2] + tri[2][2]) / 3.0;
                    t.translucent.push((depth, pi as u32, ti as u32));
                    continue;
                }
                let id = base + ti as u32 + 1;
                let cv = [
                    Cv { p: tri[0], b: [1.0, 0.0, 0.0] },
                    Cv { p: tri[1], b: [0.0, 1.0, 0.0] },
                    Cv { p: tri[2], b: [0.0, 0.0, 1.0] },
                ];
                let mut poly: smallpoly::Poly = smallpoly::Poly::new();
                if tri.iter().all(|p| p[2] >= view.near) {
                    poly.extend(cv);
                } else {
                    // Sutherland-Hodgman against the near plane.
                    for i in 0..3 {
                        let (a, b) = (cv[i], cv[(i + 1) % 3]);
                        let (ina, inb) = (a.p[2] >= view.near, b.p[2] >= view.near);
                        if ina {
                            poly.push(a);
                        }
                        if ina != inb {
                            let s = (view.near - a.p[2]) / (b.p[2] - a.p[2]);
                            poly.push(Cv { p: math::lerp(a.p, b.p, s), b: math::lerp(a.b, b.b, s) });
                        }
                    }
                }
                let proj = |c: &Cv| {
                    let iz = 1.0 / c.p[2];
                    [cx + c.p[0] * view.focal * iz, cy - c.p[1] * view.focal * iz, iz]
                };
                let p0 = proj(&poly[0]);
                for k in 1..poly.len().saturating_sub(1) {
                    let (p1, p2) = (proj(&poly[k]), proj(&poly[k + 1]));
                    raster(t, [p0, p1, p2], [poly[0].b, poly[k].b, poly[k + 1].b], id, ds);
                }
            }
            t.vs = vs;
        }
        if let Some(ao) = &self.shot.ao {
            atmos::occlusion(ao, &t.inv_z, t.w, t.h, &view, jitter[0] * 0.37 + jitter[1] * 0.71, &mut t.ao);
        }
        self.shade(&view, &xf, lights, look, t);
        self.translucent_pass(&view, &xf, lights, look, t);
    }

    /// Blend translucent triangles back to front over the shaded opaque image.
    fn translucent_pass(&self, view: &View, xf: &[Xform], lights: &[light::FrameLight], look: &Look, t: &mut Target) {
        if t.translucent.is_empty() {
            return;
        }
        let mut list = std::mem::take(&mut t.translucent);
        list.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        for &(_, pi, ti) in &list {
            let (pi, ti) = (pi as usize, ti as usize);
            let part = &self.scene.parts[pi];
            let x = &xf[pi];
            let mi = part.tri_mat[ti] as usize;
            let m = &self.scene.mats[mi];
            let (base, group_a) = (look.base[mi], look.alpha[pi]);
            let k = 3 * ti;
            let to_view = |p: V3| {
                let d = sub(x.point(p), view.eye);
                [dot(d, view.right), dot(d, view.up), dot(d, view.fwd)]
            };
            let tri = [to_view(part.pos[k]), to_view(part.pos[k + 1]), to_view(part.pos[k + 2])];
            if tri.iter().any(|p| p[2] < view.near) {
                continue;
            }
            let proj = |c: V3| {
                let iz = 1.0 / c[2];
                [view.cx + c[0] * view.focal * iz, view.cy - c[1] * view.focal * iz, iz]
            };
            let sp = [proj(tri[0]), proj(tri[1]), proj(tri[2])];
            let wn = [norm(x.dir(part.nrm[k])), norm(x.dir(part.nrm[k + 1])), norm(x.dir(part.nrm[k + 2]))];
            let wp = [x.point(part.pos[k]), x.point(part.pos[k + 1]), x.point(part.pos[k + 2])];
            let lp = [part.pos[k], part.pos[k + 1], part.pos[k + 2]];
            let (w, inv_z) = (t.w, &t.inv_z);
            let hdr = &mut t.hdr;
            let sky_ambient = look.ambient;
            raster_each(w, t.h, sp, |i, b| {
                if b[3] <= inv_z[i] {
                    return;
                }
                let mix = |v: [V3; 3]| add(add(scale(v[0], b[0]), scale(v[1], b[1])), scale(v[2], b[2]));
                let a = group_a * m.alpha * m.fade.as_ref().map_or(1.0, |fd| fd.at(mix(lp), part));
                if a <= 1e-4 {
                    return;
                }
                let p = mix(wp);
                let v = norm(sub(view.eye, p));
                let mut n = norm(mix(wn));
                if dot(n, v) < 0.0 {
                    n = scale(n, -1.0);
                }
                let surf = light::Surface { base, metallic: m.metallic, roughness: m.roughness, ao: 1.0 };
                let mut col = add(light::shade(&surf, p, n, v, lights, sky_ambient), m.emissive);
                if let Some(fog) = &look.fog {
                    let d = sub(p, view.eye);
                    col = fog.apply(col, view.eye, norm(d), math::len(d));
                }
                hdr[i] = add(scale(hdr[i], 1.0 - a), scale(col, a));
            });
        }
        t.translucent = list;
    }

    fn locate(&self, id: u32) -> (usize, usize) {
        let g = id - 1;
        let pi = self.tri_base.partition_point(|&b| b <= g) - 1;
        (pi, (g - self.tri_base[pi]) as usize)
    }

    fn shade(&self, view: &View, xf: &[Xform], lights: &[light::FrameLight], look: &Look, t: &mut Target) {
        let sky = &self.scene.sky;
        let (cx, cy) = (view.cx, view.cy);
        let inv_f = 1.0 / view.focal;
        for i in 0..t.w * t.h {
            let id = t.id[i];
            let (x, y) = ((i % t.w) as f32 + 0.5, (i / t.w) as f32 + 0.5);
            let ray = norm(add(add(scale(view.right, (x - cx) * inv_f), scale(view.up, (cy - y) * inv_f)), view.fwd));
            // Distance to what this pixel shows.
            let mut reach = look.fog.as_ref().map_or(0.0, |g| g.sky_distance);
            let col = if id == 0 {
                math::mul(sky.sample(ray), look.tint)
            } else {
                let (pi, ti) = self.locate(id);
                let part = &self.scene.parts[pi];
                let [b1, b2] = t.bary[i];
                let b0 = 1.0 - b1 - b2;
                let k = 3 * ti;
                let lerp3 = |a: V3, b: V3, c: V3| add(add(scale(a, b0), scale(b, b1)), scale(c, b2));
                let xp = &xf[pi];
                let mut n = norm(xp.dir(lerp3(part.nrm[k], part.nrm[k + 1], part.nrm[k + 2])));
                let p = xp.point(lerp3(part.pos[k], part.pos[k + 1], part.pos[k + 2]));
                let v = scale(ray, -1.0);
                if dot(n, v) < 0.0 {
                    n = scale(n, -1.0);
                }
                let mi = part.tri_mat[ti] as usize;
                let m = &self.scene.mats[mi];
                let mut surf = light::Surface { base: look.base[mi], metallic: m.metallic, roughness: m.roughness, ao: 1.0 };
                if let Some(maps) = &m.maps {
                    let uv0 = part.uv[k];
                    let (u1, u2) = (part.uv[k + 1], part.uv[k + 2]);
                    let uv = [
                        uv0[0] * b0 + u1[0] * b1 + u2[0] * b2,
                        uv0[1] * b0 + u1[1] * b1 + u2[1] * b2,
                    ];
                    let dist = math::len(sub(p, view.eye));
                    let texels = part.uv_density[ti] * maps.width() as f32 * dist * inv_f / dot(n, v).max(0.25);
                    let lod = texels.max(1e-6).log2();
                    if let Some(t) = &maps.base {
                        surf.base = t.sample(uv, lod);
                    }
                    if let Some(t) = &maps.roughness {
                        surf.roughness = t.sample(uv, lod)[0];
                    }
                    if let Some(t) = &maps.metallic {
                        surf.metallic = t.sample(uv, lod)[0];
                    }
                    if let Some(t) = &maps.ao {
                        surf.ao = t.sample(uv, lod)[0];
                    }
                    if let Some(t) = &maps.normal {
                        let c = t.sample(uv, lod);
                        let tn = [2.0 * c[0] - 1.0, 2.0 * c[1] - 1.0, 2.0 * c[2] - 1.0];
                        let tt = norm(xp.dir(part.tan[ti]));
                        let tt = norm(sub(tt, scale(n, dot(n, tt))));
                        let bt = scale(cross(n, tt), part.tan_w[ti]);
                        n = norm(add(add(scale(tt, tn[0]), scale(bt, tn[1])), scale(n, tn[2].max(0.05))));
                    }
                }
                if let Some(pr) = &m.procedural {
                    let lp = lerp3(part.pos[k], part.pos[k + 1], part.pos[k + 2]);
                    let (base, nn) = procedural(pr, lp, n, xp, part);
                    if let Some(b) = base {
                        surf.base = b;
                    }
                    n = nn;
                }
                reach = math::len(sub(p, view.eye));
                let open = self.shot.ao.as_ref().map(|ao| (t.ao[i], ao.direct.clamp(0.0, 1.0)));
                if let Some((a, _)) = open {
                    surf.ao *= a;
                }
                let lit = light::shade(&surf, p, n, v, lights, look.ambient);
                let lit = open.map_or(lit, |(a, direct)| scale(lit, 1.0 - direct * (1.0 - a)));
                add(lit, m.emissive)
            };
            t.hdr[i] = match &look.fog {
                Some(fog) => add(fog.apply(col, view.eye, ray, reach), fog.halo(view.eye, ray, reach, lights)),
                None => col,
            };
        }
        // Stars: splat each as a point over the background only.
        for &(d, b) in &sky.stars {
            let z = dot(d, view.fwd);
            if z <= 0.0 {
                continue;
            }
            let b = b * look.fog.as_ref().map_or(1.0, |g| g.transmittance(view.eye, d, g.sky_distance));
            let sx = cx + dot(d, view.right) / z * view.focal - 0.5;
            let sy = cy - dot(d, view.up) / z * view.focal - 0.5;
            if sx < 0.0 || sy < 0.0 || sx >= (t.w - 1) as f32 || sy >= (t.h - 1) as f32 {
                continue;
            }
            let (x0, y0) = (sx as usize, sy as usize);
            let (fx, fy) = (sx - x0 as f32, sy - y0 as f32);
            for (dx, dy, w) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
                let i = (y0 + dy) * t.w + x0 + dx;
                if t.id[i] == 0 {
                    t.hdr[i] = add(t.hdr[i], [b * w; 3]);
                }
            }
        }
    }

    /// HDR to 8-bit sRGB.
    fn resolve(&self, t: &mut Target, exposure: f32) {
        let post = &self.shot.post;
        post::bloom(&mut t.hdr, t.w, t.h, post, &mut t.bloom);
        for (o, c) in t.rgb.chunks_exact_mut(3).zip(&t.hdr) {
            let d = post::to_display(*c, post, exposure);
            for k in 0..3 {
                o[k] = (linear_to_srgb(d[k]) * 255.0 + 0.5) as u8;
            }
        }
    }
}

pub(crate) mod smallpoly {
    /// Up to 4 corners: a triangle clipped by one plane.
    pub struct Poly {
        v: [super::Cv; 4],
        n: usize,
    }
    impl Poly {
        pub fn new() -> Self {
            let z = super::Cv { p: [0.0; 3], b: [0.0; 3] };
            Poly { v: [z; 4], n: 0 }
        }
        pub fn push(&mut self, c: super::Cv) {
            if self.n < 4 {
                self.v[self.n] = c;
                self.n += 1;
            }
        }
        pub fn extend(&mut self, cs: [super::Cv; 3]) {
            for c in cs {
                self.push(c);
            }
        }
        pub fn len(&self) -> usize {
            self.n
        }
    }
    impl std::ops::Index<usize> for Poly {
        type Output = super::Cv;
        fn index(&self, i: usize) -> &super::Cv {
            &self.v[i]
        }
    }
}

/// Rasterise one screen triangle (`[x, y, 1/z]`) into the visibility buffer.
fn raster(t: &mut Target, p: [[f32; 3]; 3], b: [V3; 3], id: u32, double_sided: bool) {
    let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
    // Outward counter-clockwise faces turn clockwise once y points down.
    if area.abs() < 1e-12 || (area > 0.0 && !double_sided) {
        return;
    }
    let inv_area = 1.0 / area;
    let x0 = p.iter().map(|v| v[0]).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
    let x1 = (p.iter().map(|v| v[0]).fold(f32::MIN, f32::max).ceil() as isize).min(t.w as isize - 1);
    let y0 = p.iter().map(|v| v[1]).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
    let y1 = (p.iter().map(|v| v[1]).fold(f32::MIN, f32::max).ceil() as isize).min(t.h as isize - 1);
    if x1 < x0 as isize || y1 < y0 as isize {
        return;
    }
    let edge = |a: [f32; 3], c: [f32; 3], x: f32, y: f32| (c[0] - a[0]) * (y - a[1]) - (c[1] - a[1]) * (x - a[0]);
    for y in y0..=y1 as usize {
        let py = y as f32 + 0.5;
        let row = y * t.w;
        for x in x0..=x1 as usize {
            let px = x as f32 + 0.5;
            let w0 = edge(p[1], p[2], px, py) * inv_area;
            let w1 = edge(p[2], p[0], px, py) * inv_area;
            let w2 = 1.0 - w0 - w1;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let iz = w0 * p[0][2] + w1 * p[1][2] + w2 * p[2][2];
            let i = row + x;
            if iz <= t.inv_z[i] {
                continue;
            }
            t.inv_z[i] = iz;
            t.id[i] = id;
            // Perspective-correct weights of the screen corners, then of the source triangle.
            let (q0, q1, q2) = (w0 * p[0][2] / iz, w1 * p[1][2] / iz, w2 * p[2][2] / iz);
            let sb = add(add(scale(b[0], q0), scale(b[1], q1)), scale(b[2], q2));
            t.bary[i] = [sb[1], sb[2]];
        }
    }
}

/// Split every triangle into four, `levels` times (corners stay unwelded).
fn subdivide(part: &mut Part, levels: u32) {
    for _ in 0..levels {
        let n = part.tri_mat.len();
        let (mut pos, mut nrm, mut uv) = (Vec::with_capacity(12 * n), Vec::with_capacity(12 * n), Vec::with_capacity(12 * n));
        let mut per_tri = Vec::with_capacity(4 * n);
        for t in 0..n {
            let k = 3 * t;
            let mid = |a: usize, b: usize| {
                (math::lerp(part.pos[k + a], part.pos[k + b], 0.5), norm(add(part.nrm[k + a], part.nrm[k + b])),
                 [0.5 * (part.uv[k + a][0] + part.uv[k + b][0]), 0.5 * (part.uv[k + a][1] + part.uv[k + b][1])])
            };
            let c = |a: usize| (part.pos[k + a], part.nrm[k + a], part.uv[k + a]);
            let (m01, m12, m20) = (mid(0, 1), mid(1, 2), mid(2, 0));
            for tri in [[c(0), m01, m20], [m01, c(1), m12], [m20, m12, c(2)], [m01, m12, m20]] {
                for (p, nn, u) in tri {
                    pos.push(p);
                    nrm.push(nn);
                    uv.push(u);
                }
                per_tri.push(t);
            }
        }
        part.pos = pos;
        part.nrm = nrm;
        part.uv = uv;
        part.tri_mat = per_tri.iter().map(|&t| part.tri_mat[t]).collect();
        part.tan = per_tri.iter().map(|&t| part.tan[t]).collect();
        part.tan_w = per_tri.iter().map(|&t| part.tan_w[t]).collect();
        part.uv_density = per_tri.iter().map(|&t| part.uv_density[t] * 2.0).collect();
    }
}

/// Subdivide, then push each corner out from the part centre by noise; corners
/// that share a position move together, so the surface stays closed. Normals
/// are rebuilt smooth across shared positions.
fn displace(part: &mut Part, pr: &shot::Procedural) {
    subdivide(part, 2);
    for p in &mut part.pos {
        // Blender's Clouds texture at noise size 0.6 m, values spread to about 0..1.
        let q = scale(sub(*p, part.center), 1.0 / 0.6);
        let d = ((sky::fbm(q, 3, 21) - 0.5) * 3.0 + 0.5).clamp(0.0, 1.0) * pr.displace;
        let r = sub(*p, part.center);
        *p = add(*p, scale(norm(r), d));
    }
    let key = |p: V3| p.map(|c| (c * 1e4).round() as i64);
    let mut acc: std::collections::HashMap<[i64; 3], V3> = Default::default();
    for c in part.pos.chunks_exact(3) {
        let n = cross(sub(c[1], c[0]), sub(c[2], c[0]));
        for &p in c {
            let e = acc.entry(key(p)).or_insert([0.0; 3]);
            *e = add(*e, n);
        }
    }
    for (i, p) in part.pos.iter().enumerate() {
        part.nrm[i] = norm(acc[&key(*p)]);
    }
}

/// Two-tone noise colour and a bumped normal at model-space point `lp`.
fn procedural(pr: &shot::Procedural, lp: V3, n: V3, xp: &Xform, part: &Part) -> (Option<V3>, V3) {
    let oct = pr.octaves;
    // Metres per noise-space unit.
    let unit = if pr.space == "world" { 1.0 } else { (2.0 * part.radius).max(1e-3) };
    let lp = if pr.space == "world" { lp } else { add(scale(sub(lp, part.center), 1.0 / unit), [0.5; 3]) };
    let height = |q: V3| sky::fbm(scale(q, pr.scale), oct, 3) + 0.5 * sky::fbm(scale(q, pr.detail_scale), oct.min(4), 9);
    let base = pr.colors.map(|[c0, c1]| {
        let t = if pr.pattern == "bands" {
            let q = scale(lp, pr.scale);
            let along = q[match pr.axis.as_str() { "x" => 0, "y" => 1, _ => 2 }];
            let warp = pr.distortion * (2.0 * sky::fbm(q, oct, 3) - 1.0);
            0.5 + 0.5 * (20.0 * along + warp).sin()
        } else {
            let f = sky::fbm(scale(lp, pr.scale), oct, 3);
            ((f - 0.3) / 0.4).clamp(0.0, 1.0)
        };
        math::lerp(c0, c1, t)
    });
    if pr.bump <= 0.0 {
        return (base, n);
    }
    let eps = 0.25 / pr.detail_scale.max(pr.scale);
    let h0 = height(lp);
    let g = [
        (height(add(lp, [eps, 0.0, 0.0])) - h0) / eps,
        (height(add(lp, [0.0, eps, 0.0])) - h0) / eps,
        (height(add(lp, [0.0, 0.0, eps])) - h0) / eps,
    ];
    let g = scale(xp.dir(g), 1.0 / unit);
    let tangential = sub(g, scale(n, dot(n, g)));
    let k = pr.bump;
    (base, norm(sub(n, scale(tangential, k))))
}

/// Call `f(pixel, [b0, b1, b2, 1/z])` for each pixel centre inside a screen triangle
/// (`[x, y, 1/z]`), with perspective-correct barycentrics. Both windings draw.
fn raster_each(w: usize, h: usize, p: [[f32; 3]; 3], mut f: impl FnMut(usize, [f32; 4])) {
    let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
    if area.abs() < 1e-12 {
        return;
    }
    let inv_area = 1.0 / area;
    let x0 = p.iter().map(|v| v[0]).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
    let x1 = (p.iter().map(|v| v[0]).fold(f32::MIN, f32::max).ceil() as isize).min(w as isize - 1);
    let y0 = p.iter().map(|v| v[1]).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
    let y1 = (p.iter().map(|v| v[1]).fold(f32::MIN, f32::max).ceil() as isize).min(h as isize - 1);
    if x1 < x0 as isize || y1 < y0 as isize {
        return;
    }
    let edge = |a: [f32; 3], c: [f32; 3], x: f32, y: f32| (c[0] - a[0]) * (y - a[1]) - (c[1] - a[1]) * (x - a[0]);
    for y in y0..=y1 as usize {
        let py = y as f32 + 0.5;
        for x in x0..=x1 as usize {
            let px = x as f32 + 0.5;
            let w0 = edge(p[1], p[2], px, py) * inv_area;
            let w1 = edge(p[2], p[0], px, py) * inv_area;
            let w2 = 1.0 - w0 - w1;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let iz = w0 * p[0][2] + w1 * p[1][2] + w2 * p[2][2];
            f(y * w + x, [w0 * p[0][2] / iz, w1 * p[1][2] / iz, w2 * p[2][2] / iz, iz]);
        }
    }
}

/// Element `i` (from 1) of the base-`b` Halton sequence, in `0..1`.
fn halton(mut i: usize, b: usize) -> f32 {
    let (mut f, mut r) = (1.0f32, 0.0f32);
    while i > 0 {
        f /= b as f32;
        r += f * (i % b) as f32;
        i /= b;
    }
    r
}

/// Per-run statistics.
#[derive(Debug, Clone)]
pub struct Stats {
    pub frames: usize,
    pub load_s: f64,
    pub render_s: f64,
    pub threads: usize,
}

/// Expand `f_%04d.png`-style patterns (also `####`).
pub fn frame_path(pattern: &str, f: i32) -> PathBuf {
    if let Some(i) = pattern.find('%') {
        let rest = &pattern[i + 1..];
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if rest[digits.len()..].starts_with('d') {
            let width = digits.trim_start_matches('0').parse::<usize>().unwrap_or(0);
            let tail = &rest[digits.len() + 1..];
            return PathBuf::from(format!("{}{:0width$}{}", &pattern[..i], f, tail, width = width));
        }
    }
    if let Some(i) = pattern.find('#') {
        let n = pattern[i..].chars().take_while(|&c| c == '#').count();
        return PathBuf::from(format!("{}{:0n$}{}", &pattern[..i], f, &pattern[i + n..], n = n));
    }
    PathBuf::from(pattern)
}

pub fn encode_png(w: usize, h: usize, rgb: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_compression(png::Compression::Fast);
        let mut wr = enc.write_header().map_err(|e| e.to_string())?;
        wr.write_image_data(rgb).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// Render `frames` (a subset of the shot's range is fine) to `pattern`, on `threads` workers.
pub fn render_frames(
    shot: &Shot,
    scene: &Scene,
    frames: &[i32],
    pattern: &str,
    threads: usize,
) -> Result<f64, String> {
    let r = Renderer::new(shot, scene);
    let next = AtomicUsize::new(0);
    let start = Instant::now();
    let threads = threads.clamp(1, frames.len().max(1));
    let results: Vec<Result<(), String>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| -> Result<(), String> {
                    let mut t = Target::new(shot.width, shot.height);
                    loop {
                        let k = next.fetch_add(1, Ordering::Relaxed);
                        let Some(&f) = frames.get(k) else { return Ok(()) };
                        r.render_into(f, &mut t);
                        let png = encode_png(t.w, t.h, &t.rgb)?;
                        let path = frame_path(pattern, f);
                        std::fs::write(&path, png).map_err(|e| format!("write {}: {e}", path.display()))?;
                    }
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("render thread panicked".into()))).collect()
    });
    results.into_iter().collect::<Result<Vec<()>, String>>()?;
    Ok(start.elapsed().as_secs_f64())
}

/// Render one frame to RGB bytes (for tests and embedding).
pub fn render_rgb(shot: &Shot, scene: &Scene, f: i32) -> Vec<u8> {
    let r = Renderer::new(shot, scene);
    let mut t = Target::new(shot.width, shot.height);
    r.render_into(f, &mut t);
    t.rgb
}

/// Parse a shot file; returns it with the directory its paths are relative to.
pub fn read_shot(path: &Path) -> Result<(Shot, PathBuf), String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let shot: Shot = serde_json::from_str(&text).map_err(|e| format!("shot {}: {e}", path.display()))?;
    shot.validate()?;
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let root = shot.root.as_ref().map_or(dir.clone(), |r| dir.join(r));
    Ok((shot, root))
}
