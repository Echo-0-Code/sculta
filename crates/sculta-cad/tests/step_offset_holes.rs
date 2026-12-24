//! Planar faces with holes away from the face centre must tessellate watertight.

use sculta_cad::import_step_bytes;
use sculta_core::Scene;
use sculta_lang::{eval_script, Dialect};

#[test]
fn step_roundtrip_of_offset_bores_is_watertight() {
    for (r, x, y) in [(4.0, -20.0, 10.0), (2.15, 30.0, 20.0), (1.6, 0.0, 10.0)] {
        let script = format!(
            "units(\"mm\")\np = box(80, 60, 10)\n  | cut(cyl({r}, 20) | move({x}, {y}, 0))\n"
        );
        let mut scene = Scene::new();
        eval_script(&mut scene, Dialect::Pipe, &script).expect("eval script");
        let step = scene.export_scene_bytes("step").expect("export STEP");
        let imported = import_step_bytes(&step).expect("import");
        assert!(
            imported.is_watertight(),
            "r={r} at ({x},{y}): {:?}",
            imported.defect_summary()
        );
    }
}
