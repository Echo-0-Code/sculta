//! `motion(...)` and `motion_pose(...)` in a script.

use sculta_core::{motion::MANNEQUIN, Scene};
use sculta_lang::{eval_script, Dialect};

fn eval(tail: &str) -> Result<Scene, String> {
    let mut scene = Scene::new();
    eval_script(&mut scene, Dialect::Pipe, &format!("{MANNEQUIN}\n{tail}"))?;
    Ok(scene)
}

#[test]
fn a_script_layers_chains_and_overrides_clips() {
    let scene = eval(
        r#"
motion("carry", "ual1/Walk", bones="lower")
motion("carry", "ual2/Walk_Carry", bones=["Spine", "Chest", "LeftUpperArm", "RightUpperArm"])
motion("combo", "kaykit/Throw")
motion("combo", "ual1/Punch_Jab", at=1.5, speed=2, mirror=true)
motion_pose("aim", "kaykit/Ranged_Bow_Aiming_Idle", 0.5)
pose("aim", "Head", (0, 0, 20))
"#,
    )
    .expect("script");
    let rig = &scene.rig;
    rig.validate().expect("valid rig");
    assert!(rig.anims["carry"].tracks.contains_key("LeftFoot"));
    assert!(!rig.anims["carry"].tracks.contains_key("Head"));
    assert!((rig.anims["combo"].duration() - (1.5 + 0.8667 / 2.0)).abs() < 0.02, "{}", rig.anims["combo"].duration());
    assert_eq!(rig.poses["aim"]["Head"], [0.0, 0.0, 20.0]);
    assert!(rig.poses["aim"].contains_key("RightUpperArm"));
}

#[test]
fn a_rigged_export_can_be_read_back_as_a_source() {
    let scene = eval(r#"motion("walk", "kaykit/Walking_A")"#).expect("script");
    let glb = scene.export_rigged_glb(&scene.rig).expect("export").bytes;
    let mut again = Scene::new();
    again.insert_asset("walker.glb", glb);
    let script = format!("{MANNEQUIN}\nmotion(\"copy\", \"walker.glb\", from=\"walk\")\nmotion(\"walk\", \"kaykit/Walking_A\")");
    eval_script(&mut again, Dialect::Pipe, &script).expect("reads its own export");
    for i in 0..=10 {
        let t = again.rig.anims["walk"].duration() * f64::from(i) / 10.0;
        let bones = |clip: &str| again.rig.posed_bones(&again.rig.pose_named(clip, t).expect("pose")).expect("bones");
        for (a, b) in bones("walk").iter().zip(bones("copy")) {
            assert!((a.2 - b.2).len() < 0.02, "{} at {t:.2}: {:?} {:?}", a.0, a.2, b.2);
        }
    }
}

#[test]
fn errors_name_the_problem() {
    for (tail, want) in [
        (r#"motion("w")"#, "missing 'source'"),
        (r#"motion("w", "kaykit/Wlaking")"#, "no built-in motion"),
        (r#"motion("w", "ual1/Walk", from="Walk")"#, "not one"),
        (r#"motion("w", "ual1/Walk", speed=0)"#, "speed= above 0"),
        (r#"motion("w", "ual1/Walk", bones="tail")"#, "not 'tail'"),
        (r#"motion_pose("w", "ual1/Walk", 99)"#, "t= must be"),
        (r#"motion("w", "nowhere.glb")"#, "nowhere.glb"),
    ] {
        let e = eval(tail).err().unwrap_or_else(|| panic!("{tail} should fail"));
        assert!(e.contains(want), "{tail}: {e}");
    }
    let mut sandboxed = Scene::new();
    sandboxed.allow_fs_import = false;
    let e = eval_script(&mut sandboxed, Dialect::Pipe, &format!("{MANNEQUIN}\nmotion(\"w\", \"hero.glb\")")).expect_err("sandbox");
    assert!(e.contains("disabled in sandboxed mode"), "{e}");
}
