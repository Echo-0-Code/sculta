//! The opt-in PS1 look: each part of it on its own.

use sculta_cine::{encode_png, ps1, render_rgb, render_rgb_on, shot::Shot, sky::Sky, srgb_to_linear, tex::PbrMaps, AlphaMode, Renderer, Scene};
use sculta_core::{math::Vec3, mesh::PolyMesh};
use std::sync::Arc;

const SHOT: &str = r#"{
  "width": 96, "height": 64, "frames": [1, 2], "models": [],
  "cameras": [{"start": 1, "lens": 45, "eye": [6, 2.5, 2], "target": [0, 0, 0]}],
  "lights": [{"type": "sun", "dir": [-1, 0.2, -0.3], "energy": 3}]
  STYLE
}"#;

fn shot(extra: &str) -> Shot {
    let s = ps1::parse(&SHOT.replace("STYLE", extra), false).expect("shot parses");
    s.validate().expect("shot is valid");
    s
}

fn retro(settings: &str) -> Shot {
    shot(&format!(r#", "style": "ps1", "ps1": {{"upscale": 1, {settings}}}"#))
}

/// A cube with a checker texture on every face.
fn textured_cube() -> Scene {
    let mut mesh = sculta_core::primitives::make_box(2.0, 2.0, 2.0, 0);
    for f in &mut mesh.faces {
        f.uvs = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    }
    let mut scene = Scene::new();
    scene.add_mesh("cube", None, &mesh);
    let dir = std::env::temp_dir().join(format!("sculta-ps1-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let px: Vec<u8> = (0..64 * 64).flat_map(|i| if (i % 64 / 8 + i / 64 / 8) % 2 == 0 { [230, 60, 40] } else { [40, 90, 230] }).collect();
    let name = format!("checker_{:?}_baseColor.png", std::thread::current().id()).replace(['(', ')'], "");
    std::fs::write(dir.join(&name), encode_png(64, 64, &px).expect("png")).expect("texture written");
    let maps = PbrMaps::load(&dir, &name.replace("baseColor", "{channel}"), "", false, false).expect("texture reads").expect("texture found");
    let _ = std::fs::remove_file(dir.join(&name));
    scene.mats[0].maps = Some(Arc::new(maps));
    scene
}

fn differing(a: &[u8], b: &[u8]) -> usize {
    a.chunks_exact(3).zip(b.chunks_exact(3)).filter(|(a, b)| a != b).count()
}

#[test]
fn the_style_sets_what_the_file_leaves_open() {
    let s = shot(r#", "style": "ps1""#);
    assert_eq!((s.samples, s.shutter, s.texture_filter.as_str()), (1, 0.0, "nearest"));
    let s = shot(r#", "style": "ps1", "samples": 4, "shutter": 0.5, "texture_filter": "linear""#);
    assert_eq!((s.samples, s.shutter, s.texture_filter.as_str()), (4, 0.5, "linear"));
    let plain = shot(r#", "ps1": {"upscale": 4}"#);
    assert!(plain.retro.is_none() && plain.width == 96, "settings alone do not turn it on");
    assert!(ps1::parse(&SHOT.replace("STYLE", r#", "style": "n64""#), false).is_err());
    assert!(ps1::parse(&SHOT.replace("STYLE", ""), true).expect("forced").retro.is_some());
    let unloaded: Shot = serde_json::from_str(&SHOT.replace("STYLE", r#", "style": "ps1""#)).expect("parses");
    assert!(unloaded.validate().is_err(), "a style is never silently ignored");
}

#[test]
fn snap_and_affine_off_and_full_colour_is_the_plain_renderer() {
    let scene = textured_cube();
    let plain = render_rgb(&shot(r#", "texture_filter": "nearest""#), &scene, 1);
    let off = render_rgb(&retro(r#""snap": 0, "affine": 0, "color_bits": 8"#), &scene, 1);
    assert_eq!(off, plain);
}

#[test]
fn snap_and_affine_each_change_the_picture_on_their_own() {
    let scene = textured_cube();
    let at = |set: &str| render_rgb(&retro(&format!(r#"{set}, "color_bits": 8"#)), &scene, 1);
    let off = at(r#""snap": 0, "affine": 0"#);
    let snapped = at(r#""snap": 6, "affine": 0"#);
    let warped = at(r#""snap": 0, "affine": 1"#);
    assert!(differing(&off, &snapped) > 50, "snapping moves the outline and the texture");
    assert!(differing(&off, &warped) > 100, "affine mapping warps the checker");
    // Affine mapping leaves the outline alone: the same pixels are covered.
    let covered = |img: &[u8]| img.chunks_exact(3).map(|p| p != [0, 0, 0]).collect::<Vec<_>>();
    assert_eq!(covered(&off), covered(&warped));
}

#[test]
fn snapped_corners_land_on_the_grid() {
    let scene = textured_cube();
    // Seen square on, so the outline is a rectangle.
    let square = |snap: u32| {
        let text = SHOT.replace("[6, 2.5, 2]", "[6.7, 0, 0]").replace("STYLE", &format!(r#", "style": "ps1", "ps1": {{"upscale": 1, "snap": {snap}}}"#));
        let img = render_rgb(&ps1::parse(&text, false).expect("parses"), &scene, 1);
        let lit: Vec<(usize, usize)> = img.chunks_exact(3).enumerate().filter(|(_, p)| *p != [0, 0, 0]).map(|(i, _)| (i % 96, i / 96)).collect();
        let x = (lit.iter().map(|p| p.0).min(), lit.iter().map(|p| p.0).max().map(|v| v + 1));
        let y = (lit.iter().map(|p| p.1).min(), lit.iter().map(|p| p.1).max().map(|v| v + 1));
        [x.0, x.1, y.0, y.1].map(|v| v.expect("the cube shows"))
    };
    assert!(square(8).iter().all(|v| v % 8 == 0), "{:?}", square(8));
    assert!(!square(0).iter().all(|v| v % 8 == 0), "{:?}", square(0));
}

/// A bumpy sheet of quads and triangles, larger than the view.
fn sheet() -> Scene {
    const N: usize = 14;
    let mut mesh = PolyMesh::new();
    for j in 0..=N {
        for i in 0..=N {
            let (u, v) = (i as f64 / N as f64 - 0.5, j as f64 / N as f64 - 0.5);
            mesh.add_vert(Vec3::new(0.3 * (17.0 * u + 11.0 * v).sin(), 14.0 * u, 14.0 * v));
        }
    }
    for j in 0..N {
        for i in 0..N {
            let a = j * (N + 1) + i;
            mesh.add_face([a, a + 1, a + N + 2, a + N + 1], 0, None);
        }
    }
    let mut scene = Scene::new();
    scene.add_mesh("sheet", None, &mesh);
    scene.mats[0].emissive = [1.0; 3];
    scene.mats[0].double_sided = true;
    scene
}

#[test]
fn snapping_opens_no_cracks() {
    let mut scene = sheet();
    for alpha in [1.0, 0.9] {
        // Below 1 the sheet goes through the blended pass.
        scene.mats[0].alpha = alpha;
        for snap in ["1", "0.5", "1.3", "3", "7"] {
            for eye in ["[9, 0, 0]", "[9, 1.3, 0.7]", "[8, -2.1, 1.9]", "[10, 0.01, -0.02]"] {
                let text = SHOT.replace("[6, 2.5, 2]", eye).replace("STYLE", &format!(r#", "style": "ps1", "ps1": {{"upscale": 1, "snap": {snap}}}"#));
                let img = render_rgb(&ps1::parse(&text, false).expect("parses"), &scene, 1);
                let holes = img.chunks_exact(3).filter(|p| p[0] < 128).count();
                assert_eq!(holes, 0, "snap {snap}, eye {eye}, alpha {alpha}");
            }
        }
    }
}

#[test]
fn colour_comes_out_in_32_dithered_levels() {
    // Nothing but a sky of one grey.
    let mut scene = Scene::new();
    scene.sky = Sky::flat([srgb_to_linear(0.3); 3]);
    let grey = |settings: &str| render_rgb(&retro(settings), &scene, 1);
    let flat = grey(r#""dither": false"#);
    let dithered = grey(r#""dither": true"#);
    let levels: Vec<u8> = (0..32u32).map(|q| ((q * 255 + 15) / 31) as u8).collect();
    assert!(flat.iter().chain(&dithered).all(|c| levels.contains(c)));
    let distinct = |img: &[u8]| img.iter().copied().collect::<std::collections::BTreeSet<u8>>().len();
    assert_eq!((distinct(&flat), distinct(&dithered)), (1, 2), "the matrix mixes the two nearest levels");
    // The pattern repeats every 4 pixels and keeps the mean.
    let px = |x: usize, y: usize| dithered[3 * (y * 96 + x)];
    assert!((0..60).all(|y| (0..92).all(|x| px(x, y) == px(x + 4, y) && px(x, y) == px(x, y + 4))));
    let mean = dithered.iter().map(|&c| f32::from(c)).sum::<f32>() / dithered.len() as f32;
    assert!((mean - 0.3 * 255.0).abs() < 1.5, "mean {mean}");
}

#[test]
fn small_frames_enlarge_with_hard_pixels() {
    let scene = textured_cube();
    let big = shot(r#", "style": "ps1", "ps1": {"upscale": 3, "resolution": [32, 20]}"#);
    assert_eq!((big.width, big.height), (32, 20));
    let img = render_rgb(&big, &scene, 1);
    assert_eq!(img.len(), 96 * 60 * 3);
    let px = |x: usize, y: usize| &img[3 * (y * 96 + x)..][..3];
    assert!((0..60).all(|y| (0..96).all(|x| px(x, y) == px(x - x % 3, y - y % 3))));
    // Without `resolution` the frames keep the shot's size, cropped where it does not divide.
    let kept = shot(r#", "style": "ps1", "ps1": {"upscale": 5}"#);
    assert_eq!((kept.width, kept.height), (20, 13));
    assert_eq!(render_rgb(&kept, &scene, 1).len(), 96 * 64 * 3);
}

#[test]
fn threads_do_not_change_the_picture() {
    let scene = sheet();
    let s = retro(r#""snap": 7"#);
    let one = render_rgb_on(&s, &scene, 1, 1);
    for threads in [2, 5, 16] {
        assert_eq!(render_rgb_on(&s, &scene, 1, threads), one, "{threads} threads");
    }
}

#[test]
fn frame_keys_notice_the_style() {
    let scene = textured_cube();
    let key = |s: &Shot| Renderer::bare(s, &scene).frame_key(1);
    let base = key(&retro(r#""snap": 1"#));
    for other in [r#""snap": 2"#, r#""affine": 0.5"#, r#""color_bits": 6"#, r#""dither": false"#] {
        assert_ne!(base, key(&retro(other)), "{other}");
    }
    assert_ne!(base, key(&shot("")));
}

#[test]
fn a_smooth_gradient_comes_out_as_dithered_15_bit_colour() {
    // A flat sheet under a near lamp: brightness falls off smoothly across it.
    let mut scene = sheet();
    scene.mats[0].emissive = [0.0; 3];
    let lit = |settings: &str| {
        let text = SHOT
            .replace("[6, 2.5, 2]", "[9, 0, 0]")
            .replace(r#"{"type": "sun", "dir": [-1, 0.2, -0.3], "energy": 3}"#, r#"{"type": "point", "pos": [3, -4, 2], "energy": 900}"#)
            .replace("STYLE", &format!(r#", "style": "ps1", "ps1": {{"upscale": 1, {settings}}}"#));
        render_rgb(&ps1::parse(&text, false).expect("parses"), &scene, 1)
    };
    let (full, cut) = (lit(r#""color_bits": 8"#), lit(r#""color_bits": 5"#));
    let distinct = |img: &[u8], k: usize| img.chunks_exact(3).map(|p| p[k]).collect::<std::collections::BTreeSet<u8>>().len();
    for k in 0..3 {
        assert!(distinct(&full, k) > 32, "the scene is a gradient: {}", distinct(&full, k));
        assert!((8..=32).contains(&distinct(&cut, k)), "{}", distinct(&cut, k));
    }
    assert!(cut.iter().all(|&c| c == ((u32::from(c) * 31 + 127) / 255 * 255 + 15).div_euclid(31) as u8), "15-bit levels only");
    assert_ne!(cut, lit(r#""dither": false"#), "dithered");
    // Dithering keeps the brightness.
    let mean = |img: &[u8]| img.iter().map(|&c| f32::from(c)).sum::<f32>() / img.len() as f32;
    assert!((mean(&cut) - mean(&full)).abs() < 1.0, "{} and {}", mean(&cut), mean(&full));
}

/// A 2 x 2 card facing -Y with U along +X, lit only by its own white glow.
fn card() -> Scene {
    let mut mesh = PolyMesh::new();
    for [x, z] in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]] {
        mesh.add_vert(Vec3::new(x, 0.0, z));
    }
    let face = mesh.add_face([0, 1, 2, 3], 0, None);
    mesh.faces[face].uvs = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let mut scene = Scene::new();
    scene.add_mesh("card", None, &mesh);
    scene.mats[0].base = [0.0; 3];
    scene.mats[0].emissive = [1.0; 3];
    scene.mats[0].double_sided = true;
    scene
}

#[test]
fn a_see_through_card_blends_once_along_its_diagonal() {
    let mut scene = card();
    scene.mats[0].emissive = [0.5; 3];
    scene.mats[0].alpha = 0.5;
    let text = SHOT.replace("[6, 2.5, 2]", "[0, -5, 0]").replace("\"height\": 64", "\"height\": 96");
    let s = ps1::parse(&text.replace("STYLE", r#", "style": "ps1", "ps1": {"upscale": 1, "color_bits": 8}"#), false).expect("parses");
    let img = render_rgb(&s, &scene, 1);
    let lit: Vec<u8> = img.chunks_exact(3).map(|p| p[0]).filter(|&v| v > 40).collect();
    let (min, max) = (lit.iter().min().copied().unwrap_or(0), lit.iter().max().copied().unwrap_or(0));
    assert!(lit.len() > 500 && max - min < 10, "one coat everywhere: {min}..{max} over {} pixels", lit.len());
}

#[test]
fn cut_outs_stay_cut_and_follow_the_affine_texture() {
    // Green, with clear magenta stripes.
    let px: Vec<u8> = (0..16 * 16).flat_map(|i| if i % 16 / 4 % 2 == 0 { [0, 255, 0, 255] } else { [255, 0, 255, 0] }).collect();
    let dir = std::env::temp_dir().join(format!("sculta-ps1-cut-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let mut data = Vec::new();
    let mut enc = png::Encoder::new(&mut data, 16, 16);
    enc.set_color(png::ColorType::Rgba);
    enc.write_header().expect("png header").write_image_data(&px).expect("png data");
    std::fs::write(dir.join("stripes_baseColor.png"), data).expect("texture written");
    let maps = PbrMaps::load(&dir, "stripes_{channel}.png", "", false, true).expect("texture reads").expect("texture found");
    let _ = std::fs::remove_dir_all(&dir);

    let mut scene = card();
    scene.mats[0].base = [1.0; 3];
    scene.mats[0].emissive = [0.0; 3];
    scene.mats[0].maps = Some(Arc::new(maps));
    // Seen at a slant, where affine and perspective-correct mapping differ.
    let text = SHOT
        .replace("[6, 2.5, 2]", "[2.5, -2, 0.5]")
        .replace(r#"{"type": "sun", "dir": [-1, 0.2, -0.3], "energy": 3}"#, "")
        .replace("STYLE", r#", "style": "ps1", "world": {"ambient": [1, 1, 1]}, "ps1": {"upscale": 1, "color_bits": 8}"#);
    let s = ps1::parse(&text, false).expect("parses");
    let covered = |img: &[u8]| img.chunks_exact(3).filter(|p| p[1] > 60).count();
    scene.mats[0].alpha_mode = AlphaMode::Opaque;
    let whole = render_rgb(&s, &scene, 1);
    let whole = whole.chunks_exact(3).filter(|p| *p != [0, 0, 0]).count();
    // Both passes warp the stripes alike, so they cover the same pixels.
    let shape = [AlphaMode::Mask(0.5), AlphaMode::Blend].map(|mode| {
        scene.mats[0].alpha_mode = mode;
        let img = render_rgb(&s, &scene, 1);
        let green = covered(&img);
        assert!(green > whole / 4 && green < whole * 3 / 4, "{mode:?}: {green} of {whole} drawn");
        // Every pixel is the green of a solid texel or the black behind a hole.
        let odd = img.chunks_exact(3).filter(|p| *p != [0, 0, 0] && !(p[1] > 60 && p[0] < p[1] / 2)).count();
        assert_eq!(odd, 0, "{mode:?}: clear texels drawn");
        img.chunks_exact(3).map(|p| p[1] > 60).collect::<Vec<_>>()
    });
    let apart = shape[0].iter().zip(&shape[1]).filter(|(a, b)| a != b).count();
    assert!(apart < 8, "mask and blend differ in {apart} pixels");
}
