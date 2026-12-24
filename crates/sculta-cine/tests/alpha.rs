//! Base colour alpha: glTF `MASK` and `BLEND`, from embedded images and `textures` folders.

use sculta_cine::{load_scene, render_rgb, shot::Shot, srgb_to_linear, view_at_time, Renderer};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// An 8x1 image: opaque green, then clear texels that still carry magenta.
fn half_leaf(alpha: u8) -> Vec<u8> {
    let mut data = Vec::new();
    let mut enc = png::Encoder::new(&mut data, 8, 1);
    enc.set_color(png::ColorType::Rgba);
    let px: Vec<u8> = (0..8).flat_map(|x| if x < 4 { [0, 255, 0, alpha] } else { [255, 0, 255, 0] }).collect();
    enc.write_header().expect("png header").write_image_data(&px).expect("png data");
    data
}

/// Grey ground with a 2 x 2 card two metres above it, U running along +X. The
/// card's material has `image` embedded, if given, and `mode` as its `alphaMode`.
fn glb(path: &Path, image: Option<&[u8]>, mode: Option<&str>) {
    let mut bin = Vec::new();
    let (mut views, mut accessors) = (Vec::new(), Vec::new());
    let mut view = |bin: &mut Vec<u8>, data: &[u8]| {
        bin.resize(bin.len().next_multiple_of(4), 0);
        views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": data.len()}));
        bin.extend_from_slice(data);
        views.len() - 1
    };
    let mut meshes = Vec::new();
    for (i, (half, z)) in [(6.0f32, 0.0f32), (1.0, 2.0)].into_iter().enumerate() {
        // Y up, as glTF files are: Sculta's (x, y, z) is (x, z, -y) here.
        let pos: [f32; 12] = [-half, z, -half, half, z, -half, half, z, half, -half, z, half];
        let uv: [f32; 8] = [0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0];
        let index: [u16; 6] = [0, 3, 2, 0, 2, 1];
        let mut add = |bin: &mut Vec<u8>, data: Vec<u8>, mut a: Value| {
            a["bufferView"] = json!(view(bin, &data));
            accessors.push(a);
            accessors.len() - 1
        };
        let floats = |v: &[f32]| v.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>();
        let p = add(&mut bin, floats(&pos), json!({"componentType": 5126, "count": 4, "type": "VEC3", "min": [-half, z, -half], "max": [half, z, half]}));
        let n = add(&mut bin, floats(&[0.0, 1.0, 0.0].repeat(4)), json!({"componentType": 5126, "count": 4, "type": "VEC3"}));
        let t = add(&mut bin, floats(&uv), json!({"componentType": 5126, "count": 4, "type": "VEC2"}));
        let k = add(&mut bin, index.iter().flat_map(|v| v.to_le_bytes()).collect(), json!({"componentType": 5123, "count": 6, "type": "SCALAR"}));
        meshes.push(json!({"primitives": [{"attributes": {"POSITION": p, "NORMAL": n, "TEXCOORD_0": t}, "indices": k, "material": i}]}));
    }
    let flat = |name: &str, c: [f32; 4]| json!({"name": name, "doubleSided": true, "pbrMetallicRoughness": {"baseColorFactor": c, "metallicFactor": 0, "roughnessFactor": 1}});
    let mut leaf = flat("leaf", [1.0; 4]);
    let mut doc = json!({"asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0, 1]}],
        "nodes": [{"name": "ground", "mesh": 0}, {"name": "card", "mesh": 1}], "meshes": meshes});
    if let Some(image) = image {
        doc["images"] = json!([{"mimeType": "image/png", "bufferView": view(&mut bin, image)}]);
        doc["textures"] = json!([{"source": 0}]);
        leaf["pbrMetallicRoughness"]["baseColorTexture"] = json!({"index": 0});
    }
    if let Some(mode) = mode {
        leaf["alphaMode"] = json!(mode);
    }
    bin.resize(bin.len().next_multiple_of(4), 0);
    doc["materials"] = json!([flat("ground", [0.5, 0.5, 0.5, 1.0]), leaf]);
    doc["accessors"] = json!(accessors);
    doc["bufferViews"] = json!(views);
    doc["buffers"] = json!([{"byteLength": bin.len()}]);
    let mut text = doc.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut out = b"glTF".to_vec();
    for n in [2, 28 + text.len() + bin.len(), text.len(), 0x4E4F_534A] {
        out.extend((n as u32).to_le_bytes());
    }
    out.extend(&text);
    for n in [bin.len(), 0x004E_4942] {
        out.extend((n as u32).to_le_bytes());
    }
    out.extend(&bin);
    std::fs::write(path, out).expect("write the glb");
}

fn dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).expect("make the test folder");
    dir
}

/// Looking down on the card, under a sun that throws its shadow two metres along +X.
fn shot(extra: Value, model: Value) -> Shot {
    let mut s = json!({"width": 200, "height": 150, "frames": [1, 1], "samples": 1, "models": [model],
        "cameras": [{"start": 1, "lens": 35, "eye": [0, -0.01, 10], "target": [0, 0, 0]}],
        "lights": [{"type": "sun", "dir": [1, 0, -1], "energy": 3}], "world": {"ambient": [0.2, 0.2, 0.2]}});
    for (k, v) in extra.as_object().expect("an object") {
        s[k.as_str()] = v.clone();
    }
    let s: Shot = serde_json::from_value(s).expect("shot parses");
    s.validate().expect("shot is valid");
    s
}

/// The linear colour the camera sees at world point `p`.
fn seen(shot: &Shot, rgb: &[u8], p: [f32; 3]) -> [f32; 3] {
    let v = view_at_time(shot, 1, 1.0, [0.0; 2]);
    let d = [0, 1, 2].map(|k| p[k] - v.eye[k]);
    let dot = |a: [f32; 3]| a[0] * d[0] + a[1] * d[1] + a[2] * d[2];
    let (x, y) = (v.cx + dot(v.right) / dot(v.fwd) * v.focal, v.cy - dot(v.up) / dot(v.fwd) * v.focal);
    let i = 3 * (y as usize * shot.width + x as usize);
    [0, 1, 2].map(|k| srgb_to_linear(rgb[i + k] as f32 / 255.0))
}

const CARD_SOLID: [f32; 3] = [-0.5, 0.0, 2.0];
const CARD_CLEAR: [f32; 3] = [0.5, 0.0, 2.0];
/// Ground under the shadow of the card's solid half, of its clear half, and beyond it.
const SHADE_SOLID: [f32; 3] = [1.6, 0.0, 0.0];
const SHADE_CLEAR: [f32; 3] = [2.5, 0.0, 0.0];
const OPEN: [f32; 3] = [4.0, 0.0, 0.0];

fn green(c: [f32; 3]) -> bool {
    c[1] > 0.2 && c[0] < 0.05 && c[2] < 0.05
}

#[test]
fn masked_card_and_its_shadow_take_the_image_shape() {
    let root = dir("mask");
    let image = half_leaf(255);
    glb(&root.join("mask.glb"), Some(&image), Some("MASK"));
    glb(&root.join("opaque.glb"), Some(&image), None);
    glb(&root.join("bare.glb"), None, None);
    std::fs::write(root.join("mesh_leaf_baseColor.png"), &image).expect("write the map");

    let from_shot = json!({"materials": {"leaf": {"alpha_mode": "mask"}}});
    let folder = json!({"glb": "bare.glb", "textures": {"dir": "."}});
    let cases = [
        ("glTF alphaMode", shot(json!({}), json!({"glb": "mask.glb"}))),
        ("shot materials", shot(from_shot.clone(), json!({"glb": "opaque.glb"}))),
        ("textures folder", shot(from_shot, folder)),
        ("nearest", shot(json!({"texture_filter": "nearest"}), json!({"glb": "mask.glb"}))),
        ("spot lamp", shot(json!({"lights": [{"type": "spot", "pos": [-8, 0, 10], "dir": [1, 0, -1], "angle": 90, "energy": 8000}]}), json!({"glb": "mask.glb"}))),
    ];
    for (name, s) in cases {
        let scene = load_scene(&s, &root).expect("the card loads");
        let img = render_rgb(&s, &scene, 1);
        let at = |p| seen(&s, &img, p);
        assert!(green(at(CARD_SOLID)), "{name}: solid half {:?}", at(CARD_SOLID));
        // Through the hole: the grey ground.
        let hole = at(CARD_CLEAR);
        assert!((hole[0] - hole[1]).abs() < 0.02 && hole[0] > 0.1, "{name}: clear half {hole:?}");
        let (solid, clear, open) = (at(SHADE_SOLID)[1], at(SHADE_CLEAR)[1], at(OPEN)[1]);
        assert!(solid < 0.5 * open, "{name}: the solid half casts: {solid} against {open}");
        assert!(clear > 0.75 * open, "{name}: the clear half does not: {clear} against {open}");
    }

    // The default stays opaque: the hidden texels show and the whole card casts.
    let s = shot(json!({}), json!({"glb": "opaque.glb"}));
    let scene = load_scene(&s, &root).expect("loads");
    let img = render_rgb(&s, &scene, 1);
    let hidden = seen(&s, &img, CARD_CLEAR);
    assert!(hidden[0] > 0.2 && hidden[2] > 0.2 && hidden[1] < 0.05, "magenta: {hidden:?}");
    assert!(seen(&s, &img, SHADE_CLEAR)[1] < 0.5 * seen(&s, &img, OPEN)[1]);
    // A change of mode is a change of picture to `--changed`.
    let masked = shot(json!({"materials": {"leaf": {"alpha_mode": "mask"}}}), json!({"glb": "opaque.glb"}));
    let cut = load_scene(&masked, &root).expect("loads");
    assert_ne!(Renderer::bare(&s, &scene).frame_key(1), Renderer::bare(&masked, &cut).frame_key(1));
}

#[test]
fn blended_card_mixes_by_the_image_alpha() {
    let root = dir("blend");
    let image = half_leaf(128);
    glb(&root.join("blend.glb"), Some(&image), Some("BLEND"));
    glb(&root.join("bare.glb"), None, Some("BLEND"));
    std::fs::write(root.join("mesh_leaf_baseColor.png"), &image).expect("write the map");
    let unlit = json!({"lights": [], "world": {"ambient": [1, 1, 1]}});
    let mut nearest = unlit.clone();
    nearest["texture_filter"] = json!("nearest");
    let cases = [
        ("linear", shot(unlit.clone(), json!({"glb": "blend.glb"}))),
        ("nearest", shot(nearest, json!({"glb": "blend.glb"}))),
        ("textures folder", shot(unlit, json!({"glb": "bare.glb", "textures": {"dir": "."}}))),
    ];
    for (name, s) in cases {
        let scene = load_scene(&s, &root).expect("the card loads");
        let img = render_rgb(&s, &scene, 1);
        // Half green, half the grey ground behind.
        let ground = seen(&s, &img, OPEN);
        let mixed = seen(&s, &img, CARD_SOLID);
        assert!(mixed[1] > ground[1] + 0.15 && (mixed[0] - 0.5 * ground[0]).abs() < 0.03, "{name}: {mixed:?} over {ground:?}");
        // Nothing of the clear texels, not even their colour.
        let clear = seen(&s, &img, CARD_CLEAR);
        assert!((0..3).all(|k| (clear[k] - ground[k]).abs() < 0.02), "{name}: {clear:?} over {ground:?}");
        // At the edge between them, filtering must not bring their magenta in.
        let edge = seen(&s, &img, [0.01, 0.0, 2.0]);
        assert!(edge[0] <= ground[0] + 0.02 && edge[2] <= ground[2] + 0.02, "{name}: fringe {edge:?}");
    }
}

#[test]
fn alpha_settings_are_checked() {
    for (bad, say) in [(json!({"alpha_mode": "cutout"}), "alpha_mode"), (json!({"alpha_cutoff": 2}), "alpha_cutoff")] {
        let s: Shot = serde_json::from_value(json!({"width": 8, "height": 8, "frames": [1, 1], "models": [],
            "cameras": [{"start": 1, "lens": 35, "eye": [1, 0, 0], "target": [0, 0, 0]}], "materials": {"leaf": bad}}))
        .expect("parses");
        assert!(s.validate().is_err_and(|e| e.contains(say)));
    }
}

#[test]
fn masked_card_reaching_behind_a_lamp_casts_the_image_shape() {
    let root = dir("mask_behind_lamp");
    glb(&root.join("mask.glb"), Some(&half_leaf(255)), Some("MASK"));
    // Half a metre above the card and looking along +X, so both of the card's
    // triangles reach behind the lamp. A ground point x is seen through the card at
    // -0.4 + 0.2 x, so the hole begins at x = 2.
    let lamp = |shadow: bool| {
        let lamp = json!({"type": "spot", "pos": [-0.5, 0, 2.5], "dir": [1, 0, -0.4], "angle": 150, "energy": 600, "shadow": shadow});
        let s = shot(json!({"lights": [lamp]}), json!({"glb": "mask.glb"}));
        let scene = load_scene(&s, &root).expect("the card loads");
        let img = render_rgb(&s, &scene, 1);
        (s, img)
    };
    let ((s, cast), (_, open)) = (lamp(true), lamp(false));
    for y in [-1.5, 0.0, 1.5] {
        for x in [1.4, 1.7] {
            let p = [x, y, 0.0];
            let (with, without) = (seen(&s, &cast, p)[1], seen(&s, &open, p)[1]);
            assert!(with < 0.5 * without, "the solid half casts at {p:?}: {with} against {without}");
        }
        for x in [2.5, 3.5] {
            let p = [x, y, 0.0];
            let (with, without) = (seen(&s, &cast, p)[1], seen(&s, &open, p)[1]);
            assert!(with > 0.9 * without, "the clear half does not at {p:?}: {with} against {without}");
        }
    }
}
