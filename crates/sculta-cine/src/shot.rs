//! The shot file: what to load, how it moves, and which camera sees each frame.
//!
//! Coordinates are Sculta's right-handed Z-up metres. Frame numbers are the
//! shot's own (Blender-style, usually starting at 1); keys interpolate linearly
//! and hold their end values outside the keyed range.

use crate::math::{lerp, Xform, V3};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shot {
    pub width: usize,
    pub height: usize,
    #[serde(default = "default_fps")]
    pub fps: f32,
    /// First and last frame, inclusive.
    pub frames: [i32; 2],
    /// Directory the model and texture paths are relative to (default: the shot file's directory).
    #[serde(default)]
    pub root: Option<String>,
    pub models: Vec<Model>,
    /// Named transforms that whole models follow, keyed over frames.
    #[serde(default)]
    pub groups: BTreeMap<String, Group>,
    /// Camera cuts; each holds from its `start` frame until the next cut's.
    pub cameras: Vec<CameraCut>,
    /// Drop parts whose name starts with `prefix` and whose bounds centre lies
    /// within `radius` of any segment (keeps lines of sight clear).
    #[serde(default)]
    pub cull: Vec<Cull>,
    /// Display sRGB background colour (shorthand for `world.color`).
    #[serde(default)]
    pub background: [f32; 3],
    /// What lies behind the scene and lights it softly.
    #[serde(default)]
    pub world: Option<World>,
    #[serde(default)]
    pub lights: Vec<Light>,
    #[serde(default)]
    pub shadows: Shadows,
    /// Sub-frame samples per frame: each is jittered by a sub-pixel offset (anti-aliasing)
    /// and, with `shutter`, placed at a different time (motion blur). 1 = off.
    #[serde(default = "one_sample")]
    pub samples: usize,
    /// Shutter in frames (Blender's motion blur Shutter); 0 = no motion blur.
    #[serde(default)]
    pub shutter: f32,
    /// Bloom, exposure and view transform.
    #[serde(default)]
    pub post: Post,
    /// Material overrides by name (applied to every model).
    #[serde(default)]
    pub materials: BTreeMap<String, MatOverride>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct World {
    /// Display sRGB colour.
    #[serde(default)]
    pub color: Option<V3>,
    /// An equirectangular PNG (Z up, +X at the centre column), relative to `root`.
    #[serde(default)]
    pub image: Option<String>,
    /// Multiplies the colour or image.
    #[serde(default = "one")]
    pub strength: f32,
    /// Noise clouds added over the colour or image.
    #[serde(default)]
    pub nebula: Vec<Nebula>,
    #[serde(default)]
    pub stars: Option<Stars>,
    /// Linear ambient light; defaults to the world's average colour.
    #[serde(default)]
    pub ambient: Option<V3>,
}

fn one() -> f32 {
    1.0
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Nebula {
    /// Noise frequency over the unit sphere of directions.
    pub scale: f32,
    /// Linear RGB at full density.
    pub color: V3,
    /// Noise value where the cloud starts and where it is full (0..1).
    #[serde(default = "nebula_ramp")]
    pub ramp: [f32; 2],
    #[serde(default = "nebula_octaves")]
    pub octaves: u32,
    #[serde(default)]
    pub seed: u32,
}

fn nebula_ramp() -> [f32; 2] {
    [0.42, 0.75]
}

fn nebula_octaves() -> u32 {
    6
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stars {
    pub count: usize,
    /// Linear brightness of the brightest stars.
    #[serde(default = "star_brightness")]
    pub brightness: f32,
    #[serde(default)]
    pub seed: u32,
}

fn star_brightness() -> f32 {
    2.5
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Light {
    /// `sun` (parallel rays) or `point`.
    #[serde(default = "sun", rename = "type")]
    pub kind: String,
    /// Sun orientation as XYZ Euler degrees; it shines down its local -Z (as in Blender).
    #[serde(default)]
    pub rot: Option<V3>,
    /// The direction the sun's light travels; the alternative to `rot`.
    #[serde(default)]
    pub dir: Option<V3>,
    /// Point light position (in `group` space if given).
    #[serde(default)]
    pub pos: Option<Track>,
    #[serde(default)]
    pub group: Option<String>,
    /// Linear RGB.
    #[serde(default = "white")]
    pub color: V3,
    /// Sun: irradiance (Blender's Strength, W/m^2). Point: power in W (Blender's Power).
    pub energy: f32,
    /// Suns cast shadow-mapped shadows unless this is false.
    #[serde(default = "yes")]
    pub shadow: bool,
}

fn sun() -> String {
    "sun".into()
}

fn white() -> V3 {
    [1.0; 3]
}

fn yes() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shadows {
    /// Shadow map resolution per sun.
    #[serde(default = "shadow_size")]
    pub size: usize,
    /// Shadows cover the view out to this distance from the camera.
    #[serde(default = "shadow_distance")]
    pub distance: f32,
}

impl Default for Shadows {
    fn default() -> Self {
        Shadows { size: shadow_size(), distance: shadow_distance() }
    }
}

fn shadow_size() -> usize {
    2048
}

fn shadow_distance() -> f32 {
    120.0
}

fn one_sample() -> usize {
    1
}

fn default_fps() -> f32 {
    30.0
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Model {
    /// A `.glb` path; each named node becomes a part with its materials and UVs.
    pub glb: String,
    /// The group whose transform the model's parts follow.
    #[serde(default)]
    pub group: Option<String>,
    /// PBR image maps for this model's materials.
    #[serde(default)]
    pub textures: Option<Textures>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Textures {
    /// Directory of the maps, relative to `root`.
    pub dir: String,
    /// File name with `{mat}` and `{channel}` (`baseColor`, `roughness`, `metallic`, `normal`, `ambientOcclusion`).
    #[serde(default = "tex_pattern")]
    pub pattern: String,
    /// Materials to leave untextured.
    #[serde(default)]
    pub skip: Vec<String>,
    /// Multiply in the `ambientOcclusion` map too.
    #[serde(default)]
    pub ao: bool,
}

fn tex_pattern() -> String {
    "mesh_{mat}_{channel}.png".into()
}

/// Procedural surface detail for a material: two-tone noise colour and bump.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Procedural {
    /// Noise frequency per metre for colour and coarse bumps.
    #[serde(default = "proc_scale")]
    pub scale: f32,
    /// Frequency of the fine bump layer.
    #[serde(default = "proc_detail")]
    pub detail_scale: f32,
    /// Bump strength (0 = flat).
    #[serde(default = "proc_bump")]
    pub bump: f32,
    /// Linear colours at low and high noise; omit to keep the material colour.
    #[serde(default)]
    pub colors: Option<[V3; 2]>,
    #[serde(default = "proc_octaves")]
    pub octaves: u32,
    /// `object`: noise over the part's bounds scaled to 0..1 (Blender's Generated
    /// coordinates), so `scale` counts features across the part. `world`: per metre.
    #[serde(default = "proc_space")]
    pub space: String,
    /// Push vertices out from the part's centre by noise, up to this many metres
    /// (applied once at load; a rough stand-in for Blender's Displace modifier).
    #[serde(default)]
    pub displace: f32,
    /// `noise` (two-tone fBm) or `bands`: stripes along `axis` warped by noise,
    /// like Blender's Wave texture in Bands mode (`scale` matches its Scale).
    #[serde(default = "proc_pattern")]
    pub pattern: String,
    /// Band axis: `x`, `y` or `z`.
    #[serde(default = "proc_axis")]
    pub axis: String,
    /// How far noise bends the bands (Blender's Distortion).
    #[serde(default)]
    pub distortion: f32,
}

fn proc_pattern() -> String {
    "noise".into()
}
fn proc_axis() -> String {
    "z".into()
}

fn proc_space() -> String {
    "object".into()
}

fn proc_scale() -> f32 {
    3.0
}
fn proc_detail() -> f32 {
    14.0
}
fn proc_bump() -> f32 {
    0.8
}
fn proc_octaves() -> u32 {
    5
}

/// Per-material changes, by material name.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatOverride {
    #[serde(default)]
    pub procedural: Option<Procedural>,
    /// Display sRGB colour.
    #[serde(default)]
    pub color: Option<V3>,
    #[serde(default)]
    pub roughness: Option<f32>,
    #[serde(default)]
    pub metallic: Option<f32>,
    #[serde(default)]
    pub alpha: Option<f32>,
    /// Linear emissive colour.
    #[serde(default)]
    pub emissive: Option<V3>,
    #[serde(default)]
    pub emissive_strength: Option<f32>,
    /// Alpha that ramps along one axis of each part's bounds (draws blended).
    #[serde(default)]
    pub fade: Option<Fade>,
}

/// `alpha` goes from `from[1]` at `from[0]` to `to[1]` at `to[0]`, where positions
/// are 0..1 across the part's bounds on `axis` (`x`, `y` or `z`), held outside.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fade {
    pub axis: String,
    pub from: [f32; 2],
    pub to: [f32; 2],
}

impl Fade {
    pub fn at(&self, p: V3, part: &crate::Part) -> f32 {
        let a = match self.axis.as_str() {
            "y" => 1,
            "z" => 2,
            _ => 0,
        };
        let u = (p[a] - part.lo[a]) / (part.hi[a] - part.lo[a]).max(1e-6);
        let span = self.to[0] - self.from[0];
        let s = if span.abs() < 1e-6 { 1.0 } else { ((u - self.from[0]) / span).clamp(0.0, 1.0) };
        self.from[1] + (self.to[1] - self.from[1]) * s
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    #[serde(default)]
    pub loc: Option<Track>,
    /// XYZ Euler angles in degrees (Blender's default rotation mode).
    #[serde(default)]
    pub rot: Option<Track>,
    #[serde(default)]
    pub parent: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraCut {
    pub start: i32,
    /// Focal length in mm on a 36 mm sensor (fit to the longer image side, as Blender's Auto).
    #[serde(default)]
    pub lens: Option<f32>,
    /// Vertical field of view in degrees; the alternative to `lens`.
    #[serde(default)]
    pub fov_y: Option<f32>,
    pub eye: Track,
    /// The point looked at. Without one, `target_group`'s origin.
    #[serde(default)]
    pub target: Option<Track>,
    #[serde(default)]
    pub target_group: Option<String>,
    /// `eye` and `target` are in this group's space.
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default = "default_up")]
    pub up: V3,
    /// Near and far clip distances.
    #[serde(default = "default_clip")]
    pub clip: [f32; 2],
}

fn default_up() -> V3 {
    [0.0, 0.0, 1.0]
}

fn default_clip() -> [f32; 2] {
    [0.1, 2000.0]
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cull {
    pub prefix: String,
    pub radius: f32,
    pub segments: Vec<[V3; 2]>,
}

/// A constant vector, or `[[frame, [x, y, z]], ...]` keys.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum Track {
    Const(V3),
    Keys(Vec<(f32, V3)>),
}

impl Track {
    pub fn at(&self, f: f32) -> V3 {
        match self {
            Track::Const(v) => *v,
            Track::Keys(keys) => {
                let Some(first) = keys.first() else { return [0.0; 3] };
                if f <= first.0 {
                    return first.1;
                }
                for w in keys.windows(2) {
                    let (a, b) = (&w[0], &w[1]);
                    if f <= b.0 {
                        let t = if b.0 > a.0 { (f - a.0) / (b.0 - a.0) } else { 1.0 };
                        return lerp(a.1, b.1, t);
                    }
                }
                keys.last().map_or([0.0; 3], |k| k.1)
            }
        }
    }
}

impl Shot {
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=8192).contains(&self.width) || !(1..=8192).contains(&self.height) {
            return Err("width and height must each be in 1..=8192".into());
        }
        if self.frames[1] < self.frames[0] {
            return Err("frames must be [first, last] with last >= first".into());
        }
        for (name, m) in &self.materials {
            if let Some(pr) = &m.procedural {
                if !matches!(pr.pattern.as_str(), "noise" | "bands") || !matches!(pr.axis.as_str(), "x" | "y" | "z") {
                    return Err(format!("material {name}: procedural pattern must be noise|bands and axis x|y|z"));
                }
            }
        }
        if self.cameras.is_empty() {
            return Err("a shot needs at least one camera".into());
        }
        for c in &self.cameras {
            match (c.lens, c.fov_y) {
                (Some(l), None) if l > 0.0 => {}
                (None, Some(a)) if a > 0.0 && a < 180.0 => {}
                _ => return Err(format!("camera at frame {}: give one positive lens or fov_y", c.start)),
            }
            if c.target.is_none() && c.target_group.is_none() {
                return Err(format!("camera at frame {}: give target or target_group", c.start));
            }
            for g in c.parent.iter().chain(&c.target_group) {
                if !self.groups.contains_key(g) {
                    return Err(format!("camera at frame {}: unknown group `{g}`", c.start));
                }
            }
        }
        for l in &self.lights {
            match l.kind.as_str() {
                "sun" if l.rot.is_some() != l.dir.is_some() => {}
                "sun" => return Err("a sun light needs one of rot or dir".into()),
                "point" if l.pos.is_some() => {}
                "point" => return Err("a point light needs pos".into()),
                k => return Err(format!("unknown light type `{k}` (sun, point)")),
            }
            if let Some(g) = &l.group {
                if !self.groups.contains_key(g) {
                    return Err(format!("light: unknown group `{g}`"));
                }
            }
        }
        if !["standard", "agx"].contains(&self.post.view.as_str()) || !["none", "punchy"].contains(&self.post.look.as_str()) {
            return Err("post.view is standard or agx; post.look is none or punchy".into());
        }
        if !(1..=256).contains(&self.samples) || !(0.0..=1.0).contains(&self.shutter) {
            return Err("samples must be in 1..=256 and shutter in 0..=1".into());
        }
        if !(16..=8192).contains(&self.shadows.size) {
            return Err("shadows.size must be in 16..=8192".into());
        }
        for m in &self.models {
            if let Some(g) = &m.group {
                if !self.groups.contains_key(g) {
                    return Err(format!("model {}: unknown group `{g}`", m.glb));
                }
            }
        }
        Ok(())
    }

    /// The world transform of group `name` at frame `f` (parents applied).
    pub fn group_xform(&self, name: &str, f: f32) -> Xform {
        let mut chain = Vec::new();
        let mut cur = Some(name);
        while let Some(n) = cur {
            if chain.len() > 32 {
                break;
            }
            let Some(g) = self.groups.get(n) else { break };
            chain.push(g);
            cur = g.parent.as_deref();
        }
        let mut out = Xform::IDENTITY;
        for g in chain.iter().rev() {
            let loc = g.loc.as_ref().map_or([0.0; 3], |t| t.at(f));
            let rot = g.rot.as_ref().map_or([0.0; 3], |t| t.at(f));
            let local = Xform::from_euler_deg(loc, rot, 1.0);
            out = compose(&out, &local);
        }
        out
    }

    pub fn camera_at(&self, f: i32) -> &CameraCut {
        self.cameras
            .iter()
            .filter(|c| c.start <= f)
            .max_by_key(|c| c.start)
            .unwrap_or(&self.cameras[0])
    }
}

/// `a` after `b`: `p -> a(b(p))`.
pub fn compose(a: &Xform, b: &Xform) -> Xform {
    let col = |j: usize| [b.rot[0][j], b.rot[1][j], b.rot[2][j]];
    let mut rot = [[0.0; 3]; 3];
    for (i, row) in rot.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = crate::math::dot(a.rot[i], col(j));
        }
    }
    Xform { rot, scale: a.scale * b.scale, t: a.point(b.t) }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Post {
    /// `standard` (clip to sRGB) or `agx` (Blender's default filmic view).
    #[serde(default = "view_standard")]
    pub view: String,
    /// `none` or `punchy` (AgX - Punchy).
    #[serde(default = "look_none")]
    pub look: String,
    /// Stops of exposure.
    #[serde(default)]
    pub exposure: f32,
    #[serde(default)]
    pub bloom: Option<Bloom>,
}

impl Default for Post {
    fn default() -> Self {
        Post { view: view_standard(), look: look_none(), exposure: 0.0, bloom: None }
    }
}

fn view_standard() -> String {
    "standard".into()
}
fn look_none() -> String {
    "none".into()
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bloom {
    #[serde(default = "bloom_strength")]
    pub strength: f32,
    /// Scene-linear brightness where glow starts.
    #[serde(default = "one")]
    pub threshold: f32,
    /// Pyramid depth: more levels spread the glow wider.
    #[serde(default = "bloom_levels")]
    pub levels: usize,
    #[serde(default = "white")]
    pub tint: V3,
}

fn bloom_strength() -> f32 {
    0.6
}
fn bloom_levels() -> usize {
    6
}
