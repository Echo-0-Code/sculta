//! The built-in surfaces.
use image::RgbImage;
use sculta_texture::{Maps, Recipe, Surface, SURFACES};
use std::path::Path;

fn recipe(surface: &Surface) -> Recipe {
    Recipe::parse(surface.recipe, Path::new("")).expect("recipe")
}

fn rgb(png: Option<&Vec<u8>>) -> RgbImage {
    image::load_from_memory(png.expect("map")).expect("PNG").to_rgb8()
}

fn base(maps: &Maps) -> RgbImage {
    rgb(maps.base_color.as_ref())
}

/// How much one column (or row) of pixels differs from the next, all the way round.
fn steps(img: &RgbImage, across: bool) -> Vec<u32> {
    let (n, m) = if across { img.dimensions() } else { (img.height(), img.width()) };
    let at = |i: u32, j: u32| if across { img.get_pixel(i, j) } else { img.get_pixel(j, i) };
    let step = |i: u32| (0..m).map(|j| at(i, j).0.iter().zip(at((i + 1) % n, j).0).map(|(a, b)| u32::from(a.abs_diff(b))).sum::<u32>()).sum();
    (0..n).map(step).collect()
}

#[test]
fn every_surface_is_complete_and_repeats_without_a_seam() {
    for surface in SURFACES {
        let recipe = recipe(surface);
        assert_eq!(recipe.unknown_settings(), Vec::<String>::new(), "{}", surface.name);
        assert!(recipe.tile().is_some() && surface.about().len() > 10, "{}", surface.name);
        let maps = recipe.cook(Some(256)).expect("cook");
        for (map, png) in [("colour", &maps.base_color), ("normal", &maps.normal), ("orm", &maps.orm)] {
            let img = rgb(png.as_ref());
            for across in [true, false] {
                let steps = steps(&img, across);
                let (seam, inside) = steps.split_last().expect("pixels");
                let most = inside.iter().max().expect("pixels");
                assert!(*seam <= most + most / 10, "{} {map}: seam {seam}, inside at most {most}", surface.name);
            }
        }
    }
}

#[test]
fn a_seed_and_a_colour_change_every_surface() {
    for surface in SURFACES {
        let plain = base(&recipe(surface).cook(Some(64)).expect("cook"));
        let mut other = recipe(surface);
        other.reseed(7);
        assert_ne!(plain, base(&other.cook(Some(64)).expect("cook")), "{} seed", surface.name);
        let mut green = recipe(surface);
        assert!(green.set_color([0.1, 0.8, 0.1]), "{}", surface.name);
        let greens = base(&green.cook(Some(64)).expect("cook")).pixels().filter(|p| p[1] > p[0] && p[1] > p[2]).count();
        assert!(greens > 64 * 64 / 2, "{}: {greens} green pixels", surface.name);
    }
}

#[test]
fn retro_is_small_and_has_few_colours() {
    for surface in SURFACES {
        let maps = recipe(surface).cook_retro(64).expect("cook");
        assert_eq!((maps.width, maps.height), (64, 64));
        assert!(maps.normal.is_none() && maps.orm.is_none());
        let colours: std::collections::BTreeSet<_> = base(&maps).pixels().map(|p| p.0).collect();
        assert!((4..=16).contains(&colours.len()), "{}: {}", surface.name, colours.len());
    }
}
