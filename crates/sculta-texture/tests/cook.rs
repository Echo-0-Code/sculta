use craft_material_graph::rayon::ThreadPoolBuilder;
use sculta_texture::{Maps, Recipe};
use std::path::Path;

const BRICK: &str = include_str!("../../../examples/textures/brick.tcgraph");

fn recipe(text: &str) -> Recipe {
    Recipe::parse(text, Path::new("")).expect("recipe")
}

fn cook(text: &str, size: usize) -> Maps {
    recipe(text).cook(Some(size)).expect("cook")
}

fn decode(png: Option<&Vec<u8>>) -> image::DynamicImage {
    image::load_from_memory(png.expect("map")).expect("PNG")
}

fn bytes(maps: &Maps) -> Vec<(&'static str, Vec<u8>)> {
    maps.files().map(|(name, png)| (name, png.to_vec())).collect()
}

#[test]
fn the_example_cooks_to_every_map() {
    let recipe = recipe(BRICK);
    assert_eq!(recipe.unknown_settings(), Vec::<String>::new());
    let maps = recipe.cook(Some(64)).expect("cook");
    let names: Vec<_> = maps.files().map(|(name, _)| name).collect();
    assert_eq!(names, ["basecolor", "normal", "orm", "height"]);
    assert_eq!(decode(maps.base_color.as_ref()).color(), image::ColorType::Rgb8);
    assert_eq!(decode(maps.normal.as_ref()).color(), image::ColorType::Rgb8);
    assert_eq!(decode(maps.orm.as_ref()).color(), image::ColorType::Rgb8);
    assert_eq!(decode(maps.height_map.as_ref()).color(), image::ColorType::L16);
    let orm = decode(maps.orm.as_ref()).to_rgb8();
    let shades = |c: usize| orm.pixels().map(|p| p[c]).collect::<std::collections::BTreeSet<_>>().len();
    assert!(shades(0) > 20 && shades(1) > 20, "occlusion and roughness vary");
}

#[test]
fn the_bytes_do_not_depend_on_the_thread_count() {
    let on = |threads: usize| {
        let pool = ThreadPoolBuilder::new().num_threads(threads).build().expect("pool");
        pool.install(|| bytes(&cook(BRICK, 128)))
    };
    let one = on(1);
    assert!(one == on(2) && one == on(7));
}

#[test]
fn a_seed_changes_the_surface_and_is_repeatable() {
    let seeded = |seed: u32| {
        let mut r = recipe(BRICK);
        r.reseed(seed);
        bytes(&r.cook(Some(64)).expect("cook"))
    };
    assert!(seeded(0) == bytes(&cook(BRICK, 64)));
    assert!(seeded(3) == seeded(3));
    assert!(seeded(3) != seeded(0));
}

#[test]
fn the_example_tiles_in_both_directions() {
    let image = decode(cook(BRICK, 256).height_map.as_ref()).to_luma16();
    let n = image.width();
    let at = |x: u32, y: u32| f64::from(image.get_pixel(x % n, y % n)[0]);
    // The step across each line between two columns, and between two rows.
    let columns: Vec<f64> = (0..n).map(|x| (0..n).map(|y| (at(x + 1, y) - at(x, y)).abs()).sum()).collect();
    let rows: Vec<f64> = (0..n).map(|y| (0..n).map(|x| (at(x, y + 1) - at(x, y)).abs()).sum()).collect();
    for steps in [columns, rows] {
        let (seam, inside) = steps.split_last().expect("lines");
        let largest = inside.iter().copied().fold(0.0, f64::max);
        assert!(*seam <= largest * 1.05, "the seam steps {seam}, the largest inner line {largest}");
    }
}

#[test]
fn normals_point_up_the_image_and_right() {
    // A dome: above its centre the surface leans up, so green is high; to the right red is.
    let maps = cook("node 1 circle radius=0.3 softness=0.3\nnode 2 normal in=@1 strength=1\noutput normal 2", 64);
    let n = decode(maps.normal.as_ref()).to_rgb8();
    assert!(n.get_pixel(32, 20)[1] > 140 && n.get_pixel(32, 44)[1] < 115);
    assert!(n.get_pixel(44, 32)[0] > 140 && n.get_pixel(20, 32)[0] < 115);
}

#[test]
fn orm_channels_are_packed_for_gltf() {
    let text = "node 1 color r=0.2 g=0.2 b=0.2\nnode 2 color r=0.4 g=0.4 b=0.4\nnode 3 color r=0.8 g=0.8 b=0.8\n";
    let full = format!("{text}output ambient_occlusion 1\noutput roughness 2\noutput metallic 3");
    let pixel = |maps: &Maps| decode(maps.orm.as_ref()).to_rgb8().get_pixel(3, 3).0;
    let maps = cook(&full, 8);
    assert_eq!(pixel(&maps), [51, 102, 204]);
    assert!(maps.notes.is_empty());

    let maps = cook(&format!("{text}output roughness 2"), 8);
    assert_eq!(pixel(&maps), [255, 102, 0]);
    assert_eq!(maps.notes.len(), 2, "both filled channels are mentioned: {:?}", maps.notes);
    assert!(maps.base_color.is_none() && maps.normal.is_none());
}

#[test]
fn outputs_are_known_by_usage_whatever_their_identifier() {
    let maps = cook("node 1 color r=0.2 g=0.2 b=0.2\nnode 2 output in=@1 usage=\"ambient_occlusion\" identifier=\"shade\"", 8);
    assert_eq!(decode(maps.orm.as_ref()).to_rgb8().get_pixel(0, 0).0, [51, 255, 0]);
}

#[test]
fn exposed_parameters_can_be_set() {
    let mut r = recipe(BRICK);
    r.set("rows", &[4.0]).expect("exposed");
    assert!(bytes(&r.cook(Some(64)).expect("cook")) != bytes(&cook(BRICK, 64)));
    assert!(r.set("colour", &[1.0]).expect_err("not exposed").contains("colour"));
}

#[test]
fn mistakes_are_reported() {
    let error = |text: &str| Recipe::parse(text, Path::new("")).and_then(|r| r.cook(Some(8))).expect_err("an error");
    assert!(error("node 1 fmb scale=4\noutput height 1").contains("fmb"));
    assert!(error("node 1 fbm\noutput glow 1").contains("no output to write"));
    assert!(error("node 1 fbm\noutput height 1\nnode 2 output in=@1 usage=\"height\" identifier=\"h2\"").contains("more than one height"));
    assert!(error("node 1 bitmap file=\"nowhere.png\"\noutput height 1").contains("nowhere.png"));
    assert!(error("link lib \"nowhere.tcgraph\"\nnode 1 fbm\noutput height 1").contains("nowhere"));

    let typo = recipe("node 1 fbm octave=5 seed=1\noutput height 1").unknown_settings();
    assert_eq!(typo.len(), 1);
    assert!(typo[0].contains("'octave'") && typo[0].contains("octaves"));
}

#[test]
fn files_are_found_from_the_recipes_folder() {
    let dir = std::env::temp_dir().join(format!("sculta-texture-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("maps")).expect("folder");
    let photo = cook("node 1 color r=0.6 g=0.2 b=0.4\noutput basecolor 1", 8).base_color.expect("map");
    std::fs::write(dir.join("maps/photo.png"), photo).expect("write");
    std::fs::write(dir.join("photo.tcgraph"), "node 1 bitmap file=\"maps/photo.png\"\noutput basecolor 1").expect("write");
    let maps = Recipe::load(&dir.join("photo.tcgraph")).and_then(|r| r.cook(Some(8)));
    std::fs::remove_dir_all(&dir).expect("clean up");
    let image = decode(maps.expect("cook").base_color.as_ref()).to_rgb8();
    assert_eq!(image.get_pixel(4, 4).0, [153, 51, 102]);
}

/// The evaluator's own sample graphs use real settings, so none of them may raise a warning.
#[test]
fn real_settings_raise_no_warning() {
    use craft_material_graph::graph::{demo_graph_for, SPECS};
    let mut wrong = Vec::new();
    for spec in SPECS {
        if let Some(r) = demo_graph_for(spec.kind).and_then(|t| Recipe::parse(&t, Path::new("")).ok()) {
            wrong.extend(r.unknown_settings());
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
