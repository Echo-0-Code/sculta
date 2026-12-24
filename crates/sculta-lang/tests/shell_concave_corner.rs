//! `shell()` offsets a corner where three faces meet by the wall thickness on each of them,
//! even when one of those planes is split into several faces.

use sculta_core::scene::Scene;
use sculta_lang::{eval_script, Dialect};

#[test]
fn shelled_boss_on_a_plate_keeps_its_wall_thickness() {
    let mut scene = Scene::new();
    eval_script(
        &mut scene,
        Dialect::Pipe,
        "units(\"mm\")\na = box(30,30,10) | add(box(10,10,10,at=(0,0,10))) | shell(2, open_top=false)",
    )
    .unwrap();
    // 10000 solid, minus a 26x26x6 plate cavity and a 6x6x10 boss cavity.
    let volume = scene.get_part("a").unwrap().signed_volume();
    assert!(
        (volume - 5584.0).abs() < 1e-6,
        "expected 5584 mm^3, got {volume}"
    );
}
