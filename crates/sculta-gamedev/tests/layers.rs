//! `layer()` and `mask()` from script to `.glb`.

#![allow(clippy::unwrap_used, reason = "tests")]

use image::RgbImage;
use sculta_core::Scene;
use sculta_lang::{eval_script, Dialect};
use serde_json::Value;

const CRATE: &str = r#"crate = box(1) | bevel(all, 0.05, segs=2) | sub(box(0.6, 0.3, 0.6, at=(0, -0.5, 0))) | unwrap() | layer("steel", atlas=256)
crate = crate | layer("paint", color=(0.55, 0.08, 0.05), roughness=0.45) | mask("edge_wear", invert=true)
crate = crate | layer("dirt", color=(0.12, 0.09, 0.06), roughness=0.9) | mask("dirt_cavities")"#;

fn run(script: &str) -> Result<Scene, String> {
    let mut scene = Scene::new();
    eval_script(&mut scene, Dialect::Pipe, script).map(|_| scene)
}

fn error(script: &str) -> String {
    run(script).err().unwrap_or_else(|| panic!("must fail: {script}"))
}

fn glb(script: &str) -> Vec<u8> {
    run(script).expect("script").export_scene_glb_bytes(true).expect("export")
}

fn json(glb: &[u8]) -> Value {
    let len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    serde_json::from_slice(&glb[20..20 + len]).unwrap()
}

/// The base colour and occlusion/roughness/metallic images of a part.
fn images(scene: &Scene, part: &str) -> (RgbImage, RgbImage) {
    let m = &scene.get_part(part).unwrap().materials[0];
    let read = |t: &Option<sculta_core::Texture>| image::load_from_memory(&t.as_ref().unwrap().data).unwrap().to_rgb8();
    (read(&m.base_color_tex), read(&m.metallic_roughness_tex))
}

fn share(image: &RgbImage, is: impl Fn([u8; 3]) -> bool) -> f64 {
    image.pixels().filter(|p| is(p.0)).count() as f64 / f64::from(image.width() * image.height())
}

#[test]
fn paint_wears_off_at_edges_and_dirt_sits_in_corners() {
    let scene = run(CRATE).unwrap();
    let (color, orm) = images(&scene, "crate");
    let metal = share(&orm, |p| p[2] > 200);
    let paint = share(&color, |p| p[0] > 100 && p[1] < 60);
    let dirt = share(&orm, |p| p[1] > 200);
    assert!((0.01..0.25).contains(&metal), "bare metal {metal}");
    assert!(paint > 0.4, "paint {paint}");
    assert!((0.01..0.3).contains(&dirt), "dirt {dirt}");
    // Dirt is where little light gets.
    for (c, o) in color.pixels().zip(orm.pixels()).filter(|(_, o)| o[1] > 215) {
        assert!(o[0] < 200, "dirt in the open: {c:?} {o:?}");
    }
}

#[test]
fn it_is_one_material_and_one_atlas_the_same_each_time() {
    let first = glb(CRATE);
    let doc = json(&first);
    assert_eq!(doc["materials"].as_array().unwrap().len(), 1);
    let names: Vec<_> = doc["images"].as_array().unwrap().iter().map(|i| i["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["default_basecolor", "default_orm"]);
    // Charts reach the border, where a repeating image would show the other side.
    let samplers = doc["samplers"].as_array().unwrap();
    assert!(samplers.len() == 1 && samplers[0]["wrapS"] == 33071 && samplers[0]["wrapT"] == 33071, "{samplers:?}");
    assert!(first != glb(&CRATE.replace("dirt_cavities\"", "dirt_cavities\", seed=3")));

    // Two processes, because one remembers what it made. `compile` keeps the images as well.
    let dir = std::env::temp_dir().join(format!("sculta-layers-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("crate.sculta");
    std::fs::write(&script, CRATE).unwrap();
    let compiled = [1, 2].map(|_| {
        let out = dir.join("crate.glb");
        let mut run = std::process::Command::new(env!("CARGO_BIN_EXE_sculta-gamedev"));
        let run = run.arg("compile").arg(&script).arg("--out").arg(&out).output().unwrap();
        assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
        std::fs::read(out).unwrap()
    });
    assert!(compiled[0] == compiled[1]);
    assert_eq!(json(&compiled[0])["images"].as_array().unwrap().len(), 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn parts_of_one_material_share_an_atlas_and_others_do_not() {
    let part = |name: &str, x: f64, mat: &str| {
        format!("{name} = box(1, at=({x}, 0, 0)) | mat(\"{mat}\") | unwrap() | layer(\"steel\", atlas=256) | layer(\"dust\", color=(1, 0, 0)) | mask(\"dust_top\")\n")
    };
    let script = [part("a", 0.0, "tank"), part("b", 2.0, "tank"), part("c", 4.0, "wheel")].concat();
    let scene = run(&script).unwrap();
    let span = |name: &str| {
        let mesh = scene.get_part(name).unwrap();
        let mut uv = mesh.faces.iter().flat_map(|f| f.uvs.iter().copied());
        let first = uv.next().unwrap();
        uv.fold((first, first), |(lo, hi), p| ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])]))
    };
    let ((a0, a1), (b0, b1)) = (span("a"), span("b"));
    assert!(a1[0] < b0[0] || b1[0] < a0[0] || a1[1] < b0[1] || b1[1] < a0[1], "{a0:?} {a1:?} {b0:?} {b1:?}");
    let doc = json(&scene.export_scene_glb_bytes(true).unwrap());
    assert_eq!((doc["materials"].as_array().unwrap().len(), doc["images"].as_array().unwrap().len()), (2, 4));
}

#[test]
fn what_is_already_built_in_stays_out_and_later_scripts_add_to_it() {
    let mut scene = run("a = box(1) | unwrap() | layer(\"steel\", atlas=128)\nb = a | add(box(0.5, at=(0, 0, 0.6))) | unwrap()").unwrap();
    let textured = |s: &Scene, n: &str| s.get_part(n).unwrap().materials.iter().any(|m| m.base_color_tex.is_some());
    assert!(textured(&scene, "b") && !textured(&scene, "a"));
    eval_script(&mut scene, Dialect::Pipe, "b = b | layer(\"gold_polished\")").unwrap();
    let (color, _) = images(&scene, "b");
    assert!(share(&color, |p| p[0] > 240 && p[2] < 170) > 0.3);
}

#[test]
fn a_texture_under_layers_repeats_without_uvs() {
    let scene = run("w = box(1) | mat(\"w\", texture=\"brick\", texture_size=128) | layer(\"moss\", atlas=256) | mask(\"moss_ground\") | unwrap()").unwrap();
    let m = &scene.get_part("w").unwrap().materials[0];
    assert!(m.normal_tex.is_some() && m.tile.is_none());
    let (color, _) = images(&scene, "w");
    assert!(share(&color, |p| p[0] > p[1].saturating_add(40)) > 0.15, "no brick");
}

#[test]
fn mistakes_are_errors() {
    assert!(error("a = box(1) | layer(\"steel\")").contains("part 'a' has faces without UVs"));
    assert!(error("a = box(1) | unwrap() | layer(\"goo\")").contains("needs color= or texture="));
    assert!(error("a = box(1) | unwrap() | mask(\"edge_wear\")").contains("no layer to mask"));
    assert!(error("a = box(1) | unwrap() | layer(\"steel\") | mask(\"nope\")").contains("known masks: edge_wear"));
    assert!(error("a = box(1) | unwrap() | layer(\"steel\", atlas=300)").contains("atlas=300"));
    assert!(error("a = box(1) | unwrap() | layer(\"steel\", mat=\"b\")").contains("no material 'b'"));
}
