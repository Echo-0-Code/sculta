//! `bake-maps` on small models whose maps are known in advance.

use sculta_gamedev::maps::{bake_maps, BakedMaps, MapOptions};
use sculta_gamedev::{load_game_bytes, LoadedGameInput};

const LOW: &str = "body = box(1) | bevel(all, 0.1, segs=1)\nprop = body | add(box(0.4, 0.4, 0.5, at=(0, 0, 0.6))) | unwrap(angle=45, margin=0.02)";
const HIGH: &str = "body = box(1) | bevel(all, 0.1, segs=6)\nprop = body | add(box(0.4, 0.4, 0.5, at=(0, 0, 0.6)))";

fn load(script: &str) -> LoadedGameInput {
    load_game_bytes(script.as_bytes(), "sculta").expect("script")
}

fn small(maps: &[&str]) -> MapOptions {
    MapOptions { size: 256, maps: maps.iter().map(ToString::to_string).collect(), ..MapOptions::default() }
}

fn image(baked: &BakedMaps, name: &str) -> image::DynamicImage {
    let png = &baked.maps.iter().find(|m| m.0 == name).expect(name).1;
    image::load_from_memory(png).expect("png")
}

fn error(script: &str, opts: &MapOptions) -> String {
    bake_maps(&load(script), None, opts).expect_err("must fail").to_string()
}

#[test]
fn a_model_alone_gives_the_five_shape_maps_the_same_each_time() {
    let bake = || bake_maps(&load(LOW), None, &small(&[])).expect("bake");
    let first = bake();
    let names: Vec<_> = first.maps.iter().map(|m| m.0).collect();
    assert_eq!(names, ["ao", "curvature", "thickness", "position", "normal_world"]);
    assert!(first.notes.is_empty(), "{:?}", first.notes);
    assert_eq!(first.maps, bake().maps);

    // The post darkens the top around it, and the bevels are bright against the flat faces.
    let ao = image(&first, "ao").to_luma8();
    assert!(ao.pixels().any(|p| p[0] < 190) && ao.pixels().any(|p| p[0] == 255));
    let curvature = image(&first, "curvature").to_luma8();
    assert!(curvature.pixels().any(|p| p[0] > 200) && curvature.pixels().any(|p| p[0] < 60));
    assert!(matches!(image(&first, "position"), image::DynamicImage::ImageRgb16(_)));
}

#[test]
fn a_finer_model_shows_in_the_normal_map_without_a_cage_distance() {
    let bent = |opts: &MapOptions| {
        let baked = bake_maps(&load(LOW), Some(&load(HIGH)), opts).expect("bake");
        let normal = image(&baked, "normal").to_rgb8();
        normal.pixels().filter(|p| p[0].abs_diff(128) > 20 || p[1].abs_diff(128) > 20).count()
    };
    let fitted = bent(&small(&["normal"]));
    let wide = bent(&MapOptions { cage: Some(0.05), ..small(&["normal"]) });
    let narrow = bent(&MapOptions { cage: Some(0.001), ..small(&["normal"]) });
    assert!(fitted > 1000 && fitted.abs_diff(wide) * 20 < wide, "fitted {fitted}, wide {wide}");
    assert!(narrow * 2 < fitted, "narrow {narrow}, fitted {fitted}");
}

#[test]
fn what_cannot_be_baked_is_an_error_and_shared_space_a_note() {
    assert!(error(LOW, &small(&["normal"])).contains("--high"));
    assert!(error(LOW, &small(&["wear"])).contains("unknown map 'wear'"));
    assert!(error(HIGH, &small(&[])).contains("'prop' has faces without UVs"));
    assert!(error("a = box(1) | mat(\"a\", texture=\"wood\", tile=0.25)", &small(&["ao"])).contains("outside 0..1"));
    assert!(error(LOW, &MapOptions { size: 1000, ..small(&[]) }).contains("power of two"));
    assert!(error(LOW, &MapOptions { parts: vec!["nope".into()], ..small(&[]) }).contains("no part 'nope'"));

    let two = load("a = box(1) | unwrap()\nb = box(1, at=(3, 0, 0)) | unwrap()");
    assert!(bake_maps(&two, None, &small(&["ao"])).expect("bake").notes[0].contains("more than one face"));
    let one = MapOptions { parts: vec!["b".into()], ..small(&["ao"]) };
    assert!(bake_maps(&two, None, &one).expect("bake").notes.is_empty());
}
