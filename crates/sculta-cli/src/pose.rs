//! `--pose` / `--rig` / `--time` / `--frames` / `--cols` / `--frame-to`: render a rigged scene in a pose or clip frame.

use sculta_core::bone_names::BoneNames;
use sculta_core::render::Camera;
use sculta_core::rig::{render_posed_png, FrameTo, Pose, PoseRequest, Rig};
use sculta_core::{Scene, SceneError};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct PoseOptions {
    pub rig: Option<PathBuf>,
    /// Pose names, clip names or pose files. A cell is made for each pose and time.
    pub poses: Vec<String>,
    pub times: Vec<f64>,
    /// Sample this many evenly spaced times from the start of the clip to its end.
    pub frames: Option<usize>,
    pub cols: Option<usize>,
    pub frame_to: Option<FrameTo>,
}

impl PoseOptions {
    pub fn is_set(&self) -> bool {
        !self.poses.is_empty()
            || self.rig.is_some()
            || !self.times.is_empty()
            || self.frames.is_some()
            || self.cols.is_some()
            || self.frame_to.is_some()
    }
}

fn err(msg: impl Into<String>) -> SceneError {
    SceneError::OpFailed(msg.into())
}

/// A pose file is `{"Bone": [rx, ry, rz], ...}`; `{"pose": {...}}` is accepted as well.
fn read_pose_file(path: &Path, rig: &Rig) -> Result<Pose, SceneError> {
    let text = fs::read_to_string(path).map_err(|e| err(format!("read {}: {e}", path.display())))?;
    let mut value: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| err(format!("pose file {}: {e}", path.display())))?;
    if let Some(inner) = value.get("pose").filter(|v| v.is_object()).cloned() {
        value = inner;
    }
    let map: std::collections::BTreeMap<String, Vec<f64>> = serde_json::from_value(value)
        .map_err(|e| err(format!("pose file {}: expected {{\"Bone\": [rx, ry, rz]}}: {e}", path.display())))?;
    let mut pose = Pose::new();
    for (bone, v) in map {
        if rig.bone(&bone).is_none() {
            return Err(err(format!("pose file {}: unknown bone '{bone}'", path.display())));
        }
        if v.len() != 3 && v.len() != 6 {
            return Err(err(format!("pose file {}: bone '{bone}' needs 3 or 6 numbers", path.display())));
        }
        let mut a = [0.0; 6];
        a[..v.len()].copy_from_slice(&v);
        pose.insert(bone, a);
    }
    Ok(pose)
}

fn load_rig(scene: &Scene, opts: &PoseOptions) -> Result<Rig, SceneError> {
    let Some(path) = &opts.rig else {
        return Ok((*scene.rig).clone());
    };
    let text = fs::read_to_string(path).map_err(|e| err(format!("read {}: {e}", path.display())))?;
    Rig::from_json(&text).map_err(err)
}

/// Write the skinned `.glb` and its spring-bone sidecar. Returns notes for the caller to print.
pub fn export_rigged(
    scene: &Scene,
    opts: &PoseOptions,
    glb: &Path,
    game: Option<&sculta_core::GameReady>,
    names: Option<&BoneNames>,
) -> Result<Vec<String>, SceneError> {
    let rig = load_rig(scene, opts)?;
    let mut notes = match names {
        Some(names) => scene.export_rigged_glb_path_named(&rig, glb, game, names),
        None => scene.export_rigged_glb_path_with(&rig, glb, game),
    }?;
    if game.is_some() {
        let mapped = |name: &String| {
            scene.get_part(name).is_ok_and(|mesh| {
                mesh.materials.iter().any(|m| m.normal_tex.is_some() || m.metallic_roughness_tex.is_some() || m.occlusion_tex.is_some())
            })
        };
        let parts: Vec<String> = scene.part_names().into_iter().filter(mapped).collect();
        if !parts.is_empty() {
            notes.push(format!("game-ready: normal, roughness and occlusion maps are not in the atlas: {}", parts.join(", ")));
        }
    }
    Ok(notes)
}

/// `--bone-names`: a built-in scheme, or a JSON file with names of your own.
pub fn bone_names(value: &str) -> Result<BoneNames, String> {
    if let Some(names) = BoneNames::scheme(value) {
        return Ok(names);
    }
    if !Path::new(value).is_file() {
        return Err(format!("'{value}' is neither keep, godot, unity, unreal, blender or mixamo nor a JSON file"));
    }
    BoneNames::from_json(&fs::read_to_string(value).map_err(|e| format!("read {value}: {e}"))?)
}

/// Render the posed scene. Returns a line per note for the caller to print.
pub fn render(
    scene: &Scene,
    opts: &PoseOptions,
    png: &Path,
    size: usize,
    view: &str,
    camera: Option<&Path>,
) -> Result<Vec<String>, SceneError> {
    let mut rig = load_rig(scene, opts)?;
    // A pose file joins the rig's poses under the name it was given.
    for spec in &opts.poses {
        let known = spec == "rest" || rig.poses.contains_key(spec) || rig.anims.contains_key(spec);
        if !known && Path::new(spec).is_file() {
            let pose = read_pose_file(Path::new(spec), &rig)?;
            rig.poses.insert(spec.clone(), pose.into_iter().map(|(b, v)| (b, v.to_vec())).collect());
        }
    }
    let cam: Option<Camera> = camera
        .map(|path| {
            serde_json::from_slice(&fs::read(path).map_err(|e| err(format!("read {}: {e}", path.display())))?)
                .map_err(|e| err(format!("camera {}: {e}", path.display())))
        })
        .transpose()?;
    let req = PoseRequest {
        poses: opts.poses.clone(),
        times: opts.times.clone(),
        frames: opts.frames,
        cols: opts.cols,
        frame_to: opts.frame_to.unwrap_or_default(),
    };
    let (bytes, notes) = render_posed_png(scene, &rig, &req, size, view, cam.as_ref()).map_err(err)?;
    fs::write(png, bytes).map_err(|e| err(format!("write {}: {e}", png.display())))?;
    Ok(notes)
}
