//! The materials `layer()` and the wear patterns `mask()` know by name.
//!
//! Both tables are copied from TextureCraft's `crates/engine` (`materials.rs`, `smart_masks.rs`) at
//! `b7ce09a0476635466e057dc75b9cc1540ddce437`, https://github.com/storytold/texturecraft.
//! Copyright (c) 2026 ArtCraft Team and the TextureCraft contributors, MIT OR Apache-2.0
//! (`vendor/texturecraft/LICENSE-MIT`, `LICENSE-APACHE`).
//! Changed here: `sun_faded`, `snow_top` and `moss_top` start later, because they also covered walls.

/// Name, linear base colour, metallic, roughness.
pub type Preset = (&'static str, [f32; 3], f32, f32);

#[rustfmt::skip]
pub const MATERIALS: &[Preset] = &[
    ("steel", [0.56, 0.57, 0.58], 1.0, 0.34),
    ("steel_stainless", [0.65, 0.64, 0.62], 1.0, 0.24),
    ("steel_dark", [0.48, 0.48, 0.5], 1.0, 0.3),
    ("iron", [0.53, 0.53, 0.54], 1.0, 0.5),
    ("cast_iron", [0.48, 0.48, 0.48], 1.0, 0.65),
    ("copper", [0.955, 0.638, 0.538], 1.0, 0.26),
    ("copper_hammered", [0.92, 0.6, 0.5], 1.0, 0.3),
    ("brass", [0.91, 0.778, 0.423], 1.0, 0.27),
    ("bronze", [0.8, 0.56, 0.32], 1.0, 0.36),
    ("gold_polished", [1.0, 0.766, 0.336], 1.0, 0.17),
    ("silver", [0.972, 0.96, 0.915], 1.0, 0.22),
    ("aluminium", [0.913, 0.922, 0.924], 1.0, 0.42),
    ("aluminium_brushed", [0.913, 0.922, 0.924], 1.0, 0.32),
    ("steel_brushed_aniso", [0.56, 0.57, 0.58], 1.0, 0.3),
    ("chrome", [0.55, 0.556, 0.554], 1.0, 0.05),
    ("titanium", [0.542, 0.497, 0.449], 1.0, 0.32),
    ("nickel", [0.66, 0.609, 0.526], 1.0, 0.25),
    ("platinum", [0.673, 0.637, 0.585], 1.0, 0.2),
    ("zinc", [0.664, 0.824, 0.85], 1.0, 0.38),
    ("cobalt", [0.662, 0.655, 0.634], 1.0, 0.3),
    ("galvanized", [0.69, 0.71, 0.72], 1.0, 0.4),
    ("rust", [0.3, 0.1, 0.03], 0.0, 0.85),
    ("wood", [0.29, 0.15, 0.06], 0.0, 0.26),
    ("wood_oak", [0.33, 0.2, 0.09], 0.0, 0.62),
    ("wood_walnut", [0.12, 0.06, 0.03], 0.0, 0.5),
    ("wood_pine", [0.52, 0.33, 0.16], 0.0, 0.65),
    ("plywood", [0.55, 0.38, 0.21], 0.0, 0.75),
    ("bark", [0.14, 0.1, 0.07], 0.0, 0.9),
    ("wood_maple", [0.62, 0.45, 0.27], 0.0, 0.55),
    ("wood_cherry", [0.35, 0.13, 0.06], 0.0, 0.45),
    ("bamboo", [0.6, 0.5, 0.28], 0.0, 0.5),
    ("wood_painted", [0.61, 0.59, 0.54], 0.0, 0.48),
    ("concrete", [0.27, 0.26, 0.25], 0.0, 0.9),
    ("brick", [0.3, 0.075, 0.04], 0.0, 0.85),
    ("tiles_ceramic", [0.8, 0.8, 0.78], 0.0, 0.1),
    ("marble", [0.78, 0.78, 0.76], 0.0, 0.14),
    ("marble_black", [0.03, 0.03, 0.032], 0.0, 0.1),
    ("granite", [0.3, 0.27, 0.25], 0.0, 0.3),
    ("asphalt", [0.06, 0.06, 0.058], 0.0, 0.9),
    ("clay", [0.45, 0.18, 0.09], 0.0, 0.8),
    ("slate", [0.11, 0.115, 0.13], 0.0, 0.72),
    ("sandstone", [0.52, 0.38, 0.23], 0.0, 0.9),
    ("terrazzo", [0.7, 0.69, 0.66], 0.0, 0.3),
    ("sand", [0.52, 0.41, 0.26], 0.0, 0.95),
    ("mud", [0.12, 0.08, 0.05], 0.0, 0.6),
    ("cobblestone", [0.3, 0.29, 0.27], 0.0, 0.8),
    ("gravel", [0.35, 0.33, 0.3], 0.0, 0.85),
    ("plaster", [0.78, 0.76, 0.72], 0.0, 0.88),
    ("plastic_glossy", [0.8, 0.12, 0.08], 0.0, 0.16),
    ("plastic_matte", [0.18, 0.18, 0.19], 0.0, 0.6),
    ("plastic_textured", [0.035, 0.035, 0.04], 0.0, 0.55),
    ("rubber", [0.03, 0.03, 0.03], 0.0, 0.88),
    ("carbon_fiber", [0.035, 0.035, 0.04], 0.0, 0.15),
    ("fabric", [0.45, 0.47, 0.54], 0.0, 0.95),
    ("denim", [0.06, 0.09, 0.19], 0.0, 0.92),
    ("leather", [0.17, 0.08, 0.04], 0.0, 0.52),
    ("leather_black", [0.025, 0.025, 0.028], 0.0, 0.42),
    ("velvet", [0.12, 0.015, 0.09], 0.0, 0.9),
    ("linen", [0.72, 0.66, 0.55], 0.0, 0.9),
    ("wool", [0.55, 0.52, 0.48], 0.0, 0.97),
    ("ceramic", [0.8, 0.8, 0.78], 0.0, 0.08),
    ("glass", [0.88, 0.9, 0.9], 0.0, 0.03),
    ("glass_frosted", [0.84, 0.88, 0.88], 0.0, 0.45),
    ("ice", [0.72, 0.82, 0.88], 0.0, 0.12),
    ("car_paint", [0.45, 0.025, 0.03], 0.0, 0.4),
    ("skin", [0.56, 0.35, 0.27], 0.0, 0.5),
    ("wax", [0.8, 0.72, 0.55], 0.0, 0.35),
    ("cork", [0.36, 0.21, 0.1], 0.0, 0.85),
    ("paper", [0.82, 0.81, 0.77], 0.0, 0.92),
    ("snow", [0.85, 0.87, 0.9], 0.0, 0.6),
    ("bone", [0.7, 0.63, 0.5], 0.0, 0.55),
    ("moss", [0.09, 0.14, 0.04], 0.0, 0.85),
];

pub const MASKS: &[&str] = &[
    "edge_wear", "edge_chipped", "dirt_cavities", "dust_top", "ground_dirt", "rust_leaks",
    "scratches", "grunge", "paint_chips", "fingerprints", "edges_soft", "edges_sharp",
    "exposed", "thin_areas", "dust_cavities", "moss_top", "water_stains", "sun_faded",
    "snow_top", "moss_ground", "rust_cavities", "edge_scratches", "dirt_streaks", "occluded",
];

#[cfg(feature = "layers")]
use texturecraft_core::{BlendMode, EffectKind, Generator, GeneratorKind, Procedural, ProceduralKind, Projection, Source};

#[cfg(feature = "layers")]
const UP: [f32; 3] = [0.0, 1.0, 0.0];

#[cfg(feature = "layers")]
fn generator(kind: GeneratorKind, level: f32, softness: f32, noise_amount: f32) -> EffectKind {
    directional(kind, UP, level, softness, noise_amount, false)
}

#[cfg(feature = "layers")]
fn directional(kind: GeneratorKind, direction: [f32; 3], level: f32, softness: f32, noise_amount: f32, invert: bool) -> EffectKind {
    EffectKind::Generator(Generator {
        level,
        softness,
        noise_amount,
        direction,
        invert,
        detail: None,
        wear: None,
        section: None,
        light: None,
        ..Generator::new(kind)
    })
}

#[cfg(feature = "layers")]
fn pattern(kind: ProceduralKind, scale: f32, seed: u32, contrast: f32) -> EffectKind {
    EffectKind::Fill {
        source: Source::Procedural {
            pattern: Procedural { scale, seed, contrast, ..Procedural::new(kind) },
            low: [0.0; 3],
            high: [1.0; 3],
            ramp: Vec::new(),
        },
        projection: Projection::triplanar(),
        sampling: Default::default(),
    }
}

/// What makes up the mask `name`, from the bottom up, on black.
#[cfg(feature = "layers")]
#[rustfmt::skip]
pub(crate) fn mask(name: &str) -> Option<Vec<(EffectKind, BlendMode)>> {
    use texturecraft_core::BlendMode::{Lighten, Multiply, Normal};
    use texturecraft_core::GeneratorKind as G;
    use texturecraft_core::ProceduralKind as P;
    Some(match name {
        "edge_wear" => vec![(generator(G::EdgeWear, 0.55, 0.12, 0.5), Normal)],
        // Wide edge band cut by chips, plus a thin solid line right on the edge.
        "edge_chipped" => vec![
            (generator(G::EdgeWear, 0.8, 0.2, 0.3), Normal),
            (pattern(P::Chips, 3.0, 5, 1.0), Multiply),
            (generator(G::EdgeWear, 0.45, 0.06, 0.6), Lighten),
        ],
        "dirt_cavities" => vec![(generator(G::Dirt, 0.55, 0.25, 0.4), Normal)],
        "dust_top" => vec![(directional(G::Direction, UP, 0.3, 0.15, 0.3, false), Normal), (pattern(P::Clouds, 3.0, 9, 1.4), Multiply)],
        "ground_dirt" => vec![(directional(G::Position, [0.0, -1.0, 0.0], 0.35, 0.25, 0.5, false), Normal), (pattern(P::Grunge, 2.0, 12, 0.8), Multiply)],
        // Streaks on surfaces that don't face up, fed by the crevices they run out of.
        "rust_leaks" => vec![
            (pattern(P::Streaks, 3.0, 4, 1.2), Normal),
            (directional(G::Direction, UP, 0.2, 0.1, 0.0, true), Multiply),
            (generator(G::Dirt, 0.45, 0.2, 0.5), Lighten),
        ],
        "scratches" => vec![(pattern(P::Scratches, 3.0, 6, 1.0), Normal)],
        "grunge" => vec![(pattern(P::Grunge, 2.0, 8, 1.0), Normal)],
        "paint_chips" => vec![(pattern(P::Chips, 5.0, 2, 1.0), Normal), (generator(G::EdgeWear, 0.6, 0.12, 0.5), Lighten)],
        "fingerprints" => vec![(pattern(P::Smudges, 4.0, 3, 1.0), Normal)],
        // A wide, soft highlight on convex edges, and a thin clean line right on them.
        "edges_soft" => vec![(generator(G::EdgeWear, 0.35, 0.35, 0.15), Normal)],
        "edges_sharp" => vec![(generator(G::EdgeWear, 0.65, 0.05, 0.0), Normal)],
        // Open surfaces that light reaches (the opposite of cavities).
        "exposed" => vec![(generator(G::AmbientOcclusion, 0.5, 0.3, 0.0), Normal)],
        "thin_areas" => vec![(generator(G::ThinAreas, 0.3, 0.2, 0.2), Normal)],
        // Cavities filled with soft, cloudy dust.
        "dust_cavities" => vec![(generator(G::Dirt, 0.5, 0.3, 0.2), Normal), (pattern(P::Clouds, 4.0, 21, 1.2), Multiply)],
        // Patches growing on what faces up, broken up by cells.
        "moss_top" => vec![(directional(G::Direction, UP, 0.35, 0.14, 0.6, false), Normal), (pattern(P::Cells, 6.0, 17, 1.4), Multiply)],
        // Tide marks: streaks running down the sides, faded by clouds.
        "water_stains" => vec![
            (pattern(P::Streaks, 2.0, 13, 0.9), Normal),
            (directional(G::Direction, UP, 0.15, 0.2, 0.0, true), Multiply),
            (pattern(P::Clouds, 2.5, 14, 1.0), Multiply),
        ],
        // Surfaces facing the sky, softly graded.
        "sun_faded" => vec![(directional(G::Direction, UP, 0.25, 0.24, 0.1, false), Normal)],
        // A crisp cap on what faces up, with a ragged border.
        "snow_top" => vec![(directional(G::Direction, UP, 0.35, 0.08, 0.6, false), Normal)],
        // Growth creeping up from the lowest parts, in clumps.
        "moss_ground" => vec![(directional(G::Position, [0.0, -1.0, 0.0], 0.4, 0.3, 0.5, false), Normal), (pattern(P::Cells, 6.0, 25, 1.4), Multiply)],
        // Cavities eaten by blotchy corrosion.
        "rust_cavities" => vec![(generator(G::Dirt, 0.6, 0.25, 0.5), Normal), (pattern(P::Grunge, 3.0, 27, 1.3), Multiply)],
        // Scratches gathered where edges get handled.
        "edge_scratches" => vec![(generator(G::EdgeWear, 0.75, 0.3, 0.2), Normal), (pattern(P::Scratches, 4.0, 29, 1.2), Multiply)],
        // Grime running down from the crevices it collects in.
        "dirt_streaks" => vec![(pattern(P::Streaks, 2.5, 31, 1.1), Normal), (generator(G::Dirt, 0.5, 0.25, 0.4), Multiply)],
        // Hidden surfaces light hardly reaches (the opposite of exposed areas).
        "occluded" => vec![(directional(G::AmbientOcclusion, UP, 0.5, 0.3, 0.0, true), Normal)],
        _ => return None,
    })
}

#[cfg(all(test, feature = "layers"))]
#[test]
fn every_listed_mask_exists() {
    assert!(MASKS.iter().all(|m| mask(m).is_some()) && mask("nope").is_none());
}
