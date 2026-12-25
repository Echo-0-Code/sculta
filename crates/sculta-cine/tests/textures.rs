//! Photo textures in the photoreal style: folders of images tiled over a surface, and the
//! normal and metallic-roughness images inside a `.glb`.

use sculta_cine::{load_scene, parse_shot, render_rgb_on, srgb_to_linear};
use serde_json::json;
use std::path::PathBuf;

fn png(w: u32, h: u32, rgb: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.write_header().expect("png header").write_image_data(rgb).expect("png data");
    out
}

/// A 4 m square facing up, its material `floor` with these images: the first a normal map,
/// the second metallic-roughness.
fn floor(images: &[Vec<u8>]) -> Vec<u8> {
    let floats = |v: &[f32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    // glTF is Y up: this lies in Sculta's plane z = 0.
    let mut bin = floats(&[-2.0, 0.0, 2.0, 2.0, 0.0, 2.0, 2.0, 0.0, -2.0, -2.0, 0.0, -2.0]);
    bin.extend(floats(&[0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0]));
    bin.extend([0u16, 1, 2, 0, 2, 3].iter().flat_map(|i| i.to_le_bytes()));
    let mut views = vec![json!({"buffer": 0, "byteOffset": 0, "byteLength": 48}), json!({"buffer": 0, "byteOffset": 48, "byteLength": 32}), json!({"buffer": 0, "byteOffset": 80, "byteLength": 12})];
    for img in images {
        views.push(json!({"buffer": 0, "byteOffset": bin.len(), "byteLength": img.len()}));
        bin.extend(img);
    }
    bin.resize(bin.len().next_multiple_of(4), 0);
    let mut mat = json!({"name": "floor", "pbrMetallicRoughness": {"baseColorFactor": [0.5, 0.5, 0.5, 1], "metallicFactor": 0, "roughnessFactor": 1}});
    if !images.is_empty() {
        mat["normalTexture"] = json!({"index": 0});
    }
    if images.len() > 1 {
        mat["pbrMetallicRoughness"]["metallicRoughnessTexture"] = json!({"index": 1});
        mat["pbrMetallicRoughness"]["metallicFactor"] = json!(1);
    }
    let gltf = json!({
        "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}], "nodes": [{"name": "floor", "mesh": 0}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "TEXCOORD_0": 1}, "indices": 2, "material": 0}]}],
        "materials": [mat],
        "textures": (0..images.len()).map(|i| json!({"source": i})).collect::<Vec<_>>(),
        "images": (0..images.len()).map(|i| json!({"bufferView": 3 + i, "mimeType": "image/png"})).collect::<Vec<_>>(),
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3", "min": [-2, 0, -2], "max": [2, 0, 2]},
            {"bufferView": 1, "componentType": 5126, "count": 4, "type": "VEC2"},
            {"bufferView": 2, "componentType": 5123, "count": 6, "type": "SCALAR"}],
        "bufferViews": views, "buffers": [{"byteLength": bin.len()}]
    });
    let mut text = gltf.to_string().into_bytes();
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut glb = b"glTF".to_vec();
    for n in [2, (28 + text.len() + bin.len()) as u32, text.len() as u32, 0x4E4F_534A] {
        glb.extend(n.to_le_bytes());
    }
    glb.extend(&text);
    for n in [bin.len() as u32, 0x004E_4942] {
        glb.extend(n.to_le_bytes());
    }
    glb.extend(bin);
    glb
}

/// A folder of its own holding `floor.glb` and `files`.
fn folder(name: &str, glb: &[u8], files: &[(&str, Vec<u8>)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sculta_textures_{name}_{}", std::process::id()));
    std::fs::create_dir_all(dir.join("set")).expect("folder");
    std::fs::write(dir.join("floor.glb"), glb).expect("glb");
    for (f, bytes) in files {
        std::fs::write(dir.join("set").join(f), bytes).expect("image");
    }
    dir
}

/// The 2 m in the middle of the floor from above, `n` pixels square, +X to the right, in the
/// light of a sun from +X at 45 degrees. Linear.
fn above(dir: &std::path::Path, n: usize, real: bool, materials: &str) -> Vec<[f32; 3]> {
    let style = if real { r#""style": "photoreal", "photoreal": {"samples": 64, "denoise": false},"# } else { "" };
    let text = format!(
        r#"{{"width": {n}, "height": {n}, "frames": [1, 1], "models": [{{"glb": "floor.glb"}}],
            "cameras": [{{"start": 1, "fov_y": 11.4212, "eye": [0, -0.001, 10], "target": [0, 0, 0]}}],
            {style} "materials": {{"floor": {{{materials}}}}},
            "lights": [{{"type": "sun", "dir": [-1, 0, -1], "energy": 3}}]}}"#
    );
    let shot = parse_shot(&text, None).expect("shot parses");
    shot.validate().expect("shot is valid");
    let scene = load_scene(&shot, dir).expect("scene loads");
    render_rgb_on(&shot, &scene, 1, 4).chunks(3).map(|c| [0, 1, 2].map(|k| srgb_to_linear(f32::from(c[k]) / 255.0))).collect()
}

#[test]
fn a_folder_of_images_is_tiled_at_its_size() {
    // Left half red, right half blue.
    let dir = folder("size", &floor(&[]), &[("Thing_1K-PNG_Color.png", png(2, 2, &[255, 0, 0, 0, 0, 255, 255, 0, 0, 0, 0, 255]))]);
    let row = |size: f32| {
        let img = above(&dir, 32, true, &format!(r#""color": [1, 1, 1], "tiles": [{{"from": "set", "size": {size}, "tint": [0.5, 1, 1]}}]"#));
        (0..32).map(|x| img[16 * 32 + x]).collect::<Vec<_>>()
    };
    // Two metres across: 2 m tiles start in the middle, 1 m tiles twice as often. The
    // middles of the texels show the images' own colours.
    let (two, one) = (row(2.0), row(1.0));
    let red = |c: [f32; 3]| c[0] > 3.0 * c[2];
    assert!(red(two[23]) && !red(two[8]), "{two:?}");
    assert!([4, 20].iter().all(|&x| red(one[x])) && [12, 28].iter().all(|&x| !red(one[x])), "{one:?}");
    // Tinted by half in red only.
    assert!((two[23][0] / two[8][2] - 0.5).abs() < 0.08, "{two:?}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn normal_images_lean_towards_the_light_from_folders_and_inside_a_model() {
    // Leaning 45 degrees towards the image's right (+X here), straight at the sun; then away.
    let lean = |r: u8| png(1, 1, &[r, 128, 218]);
    let mean = |img: Vec<[f32; 3]>| img.iter().map(|c| c[1]).sum::<f32>() / img.len() as f32;
    for (name, r) in [("to", 218), ("away", 38)] {
        let flat = folder(name, &floor(&[]), &[("a_nor_gl_1k.png", lean(r))]);
        let bare = mean(above(&flat, 8, true, ""));
        let tiled = mean(above(&flat, 8, true, r#""tiles": [{"from": "set"}]"#));
        let inside = folder(&format!("{name}_in"), &floor(&[lean(r)]), &[]);
        let own = mean(above(&inside, 8, true, ""));
        assert!((tiled / own - 1.0).abs() < 0.03, "{name}: tiled {tiled}, inside {own}");
        // cos 0 against cos 45 for the diffuse light, a little less with its reflection.
        if name == "to" {
            assert!((1.25..1.5).contains(&(tiled / bare)), "{tiled} {bare}");
        } else {
            assert!(tiled < 0.05 * bare, "{tiled} {bare}");
        }
        // Other styles render such a model as they did before.
        assert_eq!(above(&inside, 8, false, ""), above(&flat, 8, false, ""));
        for d in [flat, inside] {
            std::fs::remove_dir_all(d).ok();
        }
    }
}

#[test]
fn a_models_metallic_roughness_image_is_used() {
    // Blue is metal: no diffuse light is left, and the mirror shows the black sky.
    let up = png(1, 1, &[128, 128, 255]);
    let dir = folder("metal", &floor(&[up.clone(), png(1, 1, &[0, 20, 255])]), &[]);
    let dull = folder("dull", &floor(&[up, png(1, 1, &[0, 255, 0])]), &[]);
    let (metal, dull_mean) = (above(&dir, 8, true, ""), above(&dull, 8, true, ""));
    assert!(metal[27][1] < 0.02 && dull_mean[27][1] > 0.2, "{metal:?} {dull_mean:?}");
    std::fs::remove_dir_all(dir).ok();
    std::fs::remove_dir_all(dull).ok();
}

#[test]
fn saturation_takes_the_colour_out_of_an_image() {
    let dir = folder("saturation", &floor(&[]), &[("a_Color.png", png(1, 1, &[200, 80, 40]))]);
    let at = |s: &str| above(&dir, 8, false, &format!(r#""color": [1, 1, 1], "tiles": [{{"from": "set", "saturation": {s}}}]"#))[36];
    let (full, none) = (at("1"), at("0"));
    std::fs::remove_dir_all(&dir).expect("clean up");
    assert!(full[0] > 2.0 * full[2], "{full:?}");
    assert!((none[0] - none[2]).abs() < 0.01, "{none:?}");
}

#[test]
fn a_folder_without_images_is_an_error() {
    let dir = folder("empty", &floor(&[]), &[("readme.txt", b"no".to_vec())]);
    let text = r#"{"width": 8, "height": 8, "frames": [1, 1], "models": [{"glb": "floor.glb"}], "cameras": [{"start": 1, "lens": 50, "eye": [0, -1, 5], "target": [0, 0, 0]}],
        "materials": {"floor": {"tiles": [{"from": "set"}]}}}"#;
    let err = load_scene(&parse_shot(text, None).expect("parses"), &dir).err().expect("nothing to tile");
    assert!(err.contains("_Color.jpg"), "{err}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_noise_filter_keeps_fine_bumps() {
    // Ridges two pixels wide, each side leaning 6 degrees, in the soft light of a big lamp.
    let ridges = png(2, 1, &[141, 128, 254, 115, 128, 254]);
    let dir = folder("ridges", &floor(&[]), &[("a_nor_gl_1k.png", ridges)]);
    let render = |set: &str| {
        let text = format!(
            r#"{{"width": 32, "height": 32, "frames": [1, 1], "models": [{{"glb": "floor.glb"}}],
                "cameras": [{{"start": 1, "fov_y": 11.4212, "eye": [0, -0.001, 10], "target": [0, 0, 0]}}],
                "style": "photoreal", "photoreal": {{{set}}},
                "materials": {{"floor": {{"tiles": [{{"from": "set", "size": 0.25}}]}}}},
                "lights": [{{"type": "point", "pos": [5, 0, 3], "energy": 1500, "radius": 2}}]}}"#
        );
        let shot = parse_shot(&text, None).expect("shot parses");
        let scene = load_scene(&shot, &dir).expect("scene loads");
        render_rgb_on(&shot, &scene, 1, 4).chunks(3).map(|c| srgb_to_linear(f32::from(c[1]) / 255.0)).collect::<Vec<f32>>()
    };
    // How much brighter the sides towards the lamp are than those away from it.
    let relief = |img: &[f32]| {
        let side = |k: usize| img.chunks(32).flat_map(|row| row.chunks(4).map(move |r| r[k] + r[(k + 1) % 4])).sum::<f32>();
        (0..4).map(side).fold(0.0, f32::max) / (0..4).map(side).fold(f32::INFINITY, f32::min) - 1.0
    };
    let (truth, filtered) = (relief(&render(r#""samples": 1024, "denoise": false"#)), relief(&render(r#""samples": 16"#)));
    assert!(truth > 0.08, "{truth}");
    assert!((filtered / truth - 1.0).abs() < 0.15, "{filtered}, without noise {truth}");
    std::fs::remove_dir_all(dir).ok();
}

/// A folder's worth of one image, `n` pixels square, light or dark by column.
fn stripes(n: u32, value: impl Fn(u32) -> u8) -> Vec<u8> {
    png(n, n, &(0..n * n).flat_map(|i| [value(i % n); 3]).collect::<Vec<u8>>())
}

#[test]
fn ridges_in_a_height_image_cast_shadows_on_the_ground_beside_them() {
    // One ridge a quarter of a tile wide, as high as it is wide: with the sun at 45 degrees
    // from +X, the ground from its far side on is dark for as far as it is high.
    let heights = stripes(64, |x| if (24..40).contains(&x) { 255 } else { 0 });
    let dir = folder("ridge", &floor(&[]), &[("a_Color.png", stripes(1, |_| 255)), ("a_Displacement.png", heights)]);
    let row = |depth: f32| above(&dir, 64, true, &format!(r#""tiles": [{{"from": "set", "size": 2, "depth": {depth}}}]"#))[32 * 64..33 * 64].iter().map(|c| c[1]).collect::<Vec<f32>>();
    let (flat, deep) = (row(0.0), row(0.5));
    // The tile's edges are in the middle of the picture, so the ridge is half on each side
    // of its borders: ground from pixel 8 to 56, in shadow from 56 back to 40.
    let left = |x: usize| deep[x] / flat[x];
    assert!(left(48) < 0.1 && left(44) < 0.1, "{deep:?}");
    assert!([4, 14, 24, 34, 60].iter().all(|&x| (left(x) - 1.0).abs() < 0.1), "{deep:?}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn occlusion_images_dim_the_sky_and_not_lamps() {
    let dir = folder("ao", &floor(&[]), &[("a_Color.png", stripes(1, |_| 255)), ("a_AmbientOcclusion.png", stripes(1, |_| 128))]);
    let mean = |light: &str, tiles: &str| {
        let text = format!(
            r#"{{"width": 8, "height": 8, "frames": [1, 1], "models": [{{"glb": "floor.glb"}}],
                "cameras": [{{"start": 1, "fov_y": 11.4212, "eye": [0, -0.001, 10], "target": [0, 0, 0]}}],
                "style": "photoreal", "photoreal": {{"samples": 64}}, "materials": {{"floor": {{{tiles}}}}}, {light}}}"#
        );
        let shot = parse_shot(&text, None).expect("shot parses");
        let img = render_rgb_on(&shot, &load_scene(&shot, &dir).expect("scene loads"), 1, 4);
        img.iter().map(|&v| srgb_to_linear(f32::from(v) / 255.0)).sum::<f32>() / img.len() as f32
    };
    let set = r#""tiles": [{"from": "set"}]"#;
    let sky = r#""world": {"color": [0.8, 0.8, 0.8]}"#;
    let share = mean(sky, set) / mean(sky, "");
    assert!((share - 0.5).abs() < 0.03, "{share}");
    let sun = r#""world": {"color": [0, 0, 0]}, "lights": [{"type": "sun", "dir": [-1, 0, -1], "energy": 3}]"#;
    let share = mean(sun, set) / mean(sun, "");
    assert!((share - 1.0).abs() < 0.03, "{share}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn emission_images_glow_where_they_are_bright() {
    let dir = folder("glow", &floor(&[]), &[("a_Color.png", stripes(1, |_| 255)), ("a_Emission.png", stripes(2, |x| if x == 0 { 188 } else { 0 }))]);
    let row = |real: bool| {
        let img = above(&dir, 32, real, r#""tiles": [{"from": "set", "size": 2}], "emissive_strength": 0.5"#);
        (img[16 * 32 + 23][1], img[16 * 32 + 8][1])
    };
    // The sun lights both halves alike; sRGB 188 is half of white.
    for real in [true, false] {
        let (bright, dark) = row(real);
        assert!((bright - dark - 0.25).abs() < 0.02, "{real}: {bright} {dark}");
    }
    std::fs::remove_dir_all(dir).ok();
}
