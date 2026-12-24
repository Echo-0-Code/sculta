//! Image textures in a game-ready export: drawn into the one atlas through the part's own UVs.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "tests")]

use sculta_core::mesh::Texture;
use sculta_core::{GameReady, Scene};
use sculta_lang::{eval_script_typed, Dialect};
use serde_json::Value;

const SIDE: usize = 64;

/// Four flat quarters: red, green, blue, grey.
fn quarters() -> Vec<u8> {
    let color = [[200, 30, 20], [10, 180, 60], [40, 60, 220], [128, 128, 128]];
    let pixels: Vec<u8> = (0..SIDE * SIDE).flat_map(|i| color[(i % SIDE) * 2 / SIDE + (i / SIDE) * 2 / SIDE * 2]).collect();
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_raw(SIDE as u32, SIDE as u32, pixels).unwrap().write_to(&mut png, image::ImageFormat::Png).unwrap();
    png.into_inner()
}

/// Two sheets, `a` with the image, and `b` with it when `both`. `place` gives the glTF UV of a corner
/// from its x and z, for `a` and for `b`.
fn scene(both: bool, place: impl Fn(bool, f32, f32) -> [f32; 2]) -> Scene {
    let src = "a = box(1, 1, 1, at=(0.5, 0, 0.5)) | mat(\"a\", color=(1, 1, 1))\n\
        b = box(1, 1, 1, at=(3.5, 0, 0.5)) | mat(\"b\", color=(1, 0.5, 0.25))\n\
        bone(\"Root\", \"\", (0, 0, 0), (0, 0, 1))\nbind(\"a\", \"Root\")\nbind(\"b\", \"Root\")";
    let mut scene = Scene::new();
    eval_script_typed(&mut scene, Dialect::Pipe, src).unwrap();
    for name in ["a", "b"] {
        let mut mesh = (**scene.get_part(name).unwrap()).clone();
        // Only the front, so every texel has one place on the model.
        mesh.faces.retain(|f| f.verts.iter().all(|&v| mesh.verts[v].y < -0.4));
        let shift = if name == "a" { 0.0 } else { 3.0 };
        for face in &mut mesh.faces {
            let uv = |&v: &usize| place(name == "a", (mesh.verts[v].x - shift) as f32, mesh.verts[v].z as f32);
            // Faces hold V upwards.
            face.uvs = face.verts.iter().map(uv).map(|[u, v]| [u, 1.0 - v]).collect();
        }
        if name == "a" || both {
            for m in &mut mesh.materials {
                m.base_color_tex =
                    Some(Texture { name: "skin".into(), mime: "image/png", data: quarters().into(), sampler: [9729, 9987, 10497, 10497], alpha: Default::default() });
            }
        }
        scene.set_part(name, mesh).unwrap();
    }
    scene
}

fn view(json: &Value, bin: &[u8], index: &Value) -> Vec<u8> {
    let view = &json["bufferViews"][index.as_u64().unwrap() as usize];
    let at = view["byteOffset"].as_u64().unwrap() as usize;
    bin[at..at + view["byteLength"].as_u64().unwrap() as usize].to_vec()
}

fn floats(json: &Value, bin: &[u8], accessor: &Value, per: usize) -> Vec<Vec<f32>> {
    let acc = &json["accessors"][accessor.as_u64().unwrap() as usize];
    let all: Vec<f32> =
        view(json, bin, &acc["bufferView"]).chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
    all.chunks(per).map(<[f32]>::to_vec).collect()
}

type Written = (Vec<Vec<f32>>, Vec<Vec<f32>>, Vec<usize>, image::RgbImage);

/// The one mesh's positions, UVs, indices and atlas.
fn export(scene: &Scene, atlas_size: u32) -> Written {
    let glb = scene.export_rigged_glb_with(&scene.rig, Some(&GameReady { atlas_size, roughness_map: false })).unwrap().bytes;
    let len = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
    let (json, bin): (Value, _) = (serde_json::from_slice(&glb[20..20 + len]).unwrap(), &glb[28 + len..]);
    for key in ["meshes", "materials", "textures", "images"] {
        assert_eq!(json[key].as_array().unwrap().len(), 1, "{key}");
    }
    let prim = &json["meshes"][0]["primitives"][0];
    let index = &json["accessors"][prim["indices"].as_u64().unwrap() as usize];
    let indices = view(&json, bin, &index["bufferView"]).chunks_exact(2).map(|b| usize::from(u16::from_le_bytes([b[0], b[1]]))).collect();
    let png = view(&json, bin, &json["images"][0]["bufferView"]);
    (
        floats(&json, bin, &prim["attributes"]["POSITION"], 3),
        floats(&json, bin, &prim["attributes"]["TEXCOORD_0"], 2),
        indices,
        image::load_from_memory(&png).unwrap().into_rgb8(),
    )
}

/// Atlas colour at `x`, `z` on the model.
fn color_at(out: &Written, x: f32, z: f32) -> [u8; 3] {
    let (positions, uvs, indices, atlas) = out;
    for t in indices.chunks_exact(3) {
        // glTF y is model z.
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| [positions[i][0], positions[i][1]]);
        let cross = |p: [f32; 2], q: [f32; 2], r: [f32; 2]| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
        let area = cross(a, b, c);
        let w = [cross(b, c, [x, z]), cross(c, a, [x, z]), cross(a, b, [x, z])].map(|v| v / area);
        if w.iter().all(|w| *w >= 0.0) {
            let at = |k: usize| (0..3).map(|i| w[i] * uvs[t[i]][k]).sum::<f32>() * atlas.width() as f32;
            return atlas.get_pixel(at(0) as u32, at(1) as u32).0;
        }
    }
    panic!("nothing at {x}, {z}");
}

fn near(a: [u8; 3], b: [u8; 3]) {
    assert!(a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 1), "{a:?} is not {b:?}");
}

#[test]
fn an_image_is_drawn_through_the_uvs_of_its_part_beside_a_plain_one() {
    // `a` covers the image twice each way, so its UVs repeat and cannot be kept.
    let out = export(&scene(false, |_, x, z| [2.0 * x, 2.0 * (1.0 - z)]), 256);
    for tile in [0.0, 0.5] {
        near(color_at(&out, tile + 0.12, 0.88 - tile), [200, 30, 20]);
        near(color_at(&out, tile + 0.38, 0.88 - tile), [10, 180, 60]);
        near(color_at(&out, tile + 0.12, 0.62 - tile), [40, 60, 220]);
        near(color_at(&out, tile + 0.38, 0.62 - tile), [128, 128, 128]);
    }
    near(color_at(&out, 3.5, 0.5), [255, 128, 64]);
}

#[test]
fn a_layout_that_is_one_atlas_already_is_kept() {
    // Left half for `a`, right half for `b`, which tints the image.
    let out = export(&scene(true, |a, x, z| [x * 0.5 + if a { 0.0 } else { 0.5 }, 1.0 - z]), SIDE as u32);
    for (p, uv) in out.2.iter().map(|&i| (&out.0[i], &out.1[i])) {
        let want = [if p[0] < 2.0 { p[0] * 0.5 } else { (p[0] - 3.0) * 0.5 + 0.5 }, 1.0 - p[1]];
        assert!((uv[0] - want[0]).abs() < 1e-6 && (uv[1] - want[1]).abs() < 1e-6, "{p:?} {uv:?}");
    }
    // As large as the image, so untinted texels are the image's own to the last bit.
    let own = image::load_from_memory(&quarters()).unwrap().into_rgb8();
    for y in 0..SIDE as u32 {
        for x in 0..SIDE as u32 / 2 {
            assert_eq!(out.3.get_pixel(x, y), own.get_pixel(x, y), "{x} {y}");
        }
    }
    let tinted = color_at(&out, 3.5, 0.25);
    assert_eq!(tinted[0], 128);
    assert!(tinted[1] < 70 && tinted[2] < 40, "{tinted:?}");
}

#[test]
fn a_palette_layout_is_unwrapped() {
    // Every corner of `a` points at one spot of the image, as palette-coloured models do.
    let out = export(&scene(true, |a, _, _| if a { [0.25, 0.25] } else { [0.75, 0.75] }), 256);
    for (x, z) in [(0.1, 0.1), (0.9, 0.5), (0.5, 0.9)] {
        near(color_at(&out, x, z), [200, 30, 20]);
    }
    assert!(out.1.iter().any(|uv| uv != &out.1[0]));
}
