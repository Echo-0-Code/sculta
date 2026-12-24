//! `reach(..., aim=, up=)`: the script form sets the direction and roll of the hand.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "tests")]

use sculta_core::math::Vec3;
use sculta_core::Scene;
use sculta_lang::{eval_script_typed, Dialect};

const ARM: &str = r#"
a = box(0.1, 0.02, 0.02, at=(0.35, 0, 0))
bone("Upper", "", (0,0,0), (0.3,0,0))
bone("Lower", "Upper", (0.3,0,0), (0.57,0,0))
bone("Hand", "Lower", (0.57,0,0), (0.66,0,0))
bind("a", "Hand")
"#;

#[test]
fn reach_and_reach_key_aim_the_hand() {
    let mut scene = Scene::new();
    let src = format!(
        "{ARM}reach(\"grab\", \"Lower\", (0.2,0.35,-0.1), bend=(0,0,-1), aim=(0,1,0), up=(0,0,1))\n\
         reach_key(\"take\", 0.5, \"Lower\", (0.2,0.35,-0.1), bend=(0,0,-1), aim=(0,1,0), up=(0,0,1))\n"
    );
    eval_script_typed(&mut scene, Dialect::Pipe, &src).expect("script evaluates");
    for (name, time) in [("grab", 0.0), ("take", 0.5)] {
        let pose = scene.rig.pose_named(name, time).unwrap();
        let bones = scene.rig.posed_bones(&pose).unwrap();
        let (_, head, tail) = &bones[2];
        assert!((*head - Vec3::new(0.2, 0.35, -0.1)).len() < 1e-6, "{name}: {head:?}");
        assert!((*tail - *head - Vec3::new(0.0, 0.09, 0.0)).len() < 1e-6, "{name}: {tail:?}");
    }
}
