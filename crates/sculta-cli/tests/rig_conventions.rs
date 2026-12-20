//! Checks the "Rig conventions" in SKILL.md and llms.txt against the engine (#98).
#![allow(clippy::unwrap_used, reason = "tests")]

use sculta_core::math::Vec3;
use sculta_core::rig::Pose;
use sculta_core::Scene;
use sculta_lang::{eval_script, Dialect};
use std::path::PathBuf;
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn eval(src: &str) -> Scene {
    let mut s = Scene::new();
    s.strict_manifold = true;
    eval_script(&mut s, Dialect::Pipe, src).unwrap_or_else(|e| panic!("{src}\n{e}"));
    s
}

fn pose(scene: &Scene, name: &str, time: f64) -> Pose {
    scene.rig.pose_named(name, time).unwrap()
}

fn close(a: Vec3, b: [f64; 3]) -> bool {
    (a - Vec3::from_array(b)).len() < 1e-6
}

#[test]
fn skill_and_llms_have_the_rig_conventions_section() {
    for file in ["SKILL.md", "llms.txt"] {
        let text = std::fs::read_to_string(root().join(file)).unwrap();
        let at = text.find("Rig conventions").unwrap_or_else(|| panic!("{file} has no Rig conventions section"));
        let section = &text[at..];
        for needle in [
            "world axes at the bone's head",
            "Positive `rx` turns +Y toward +Z",
            "negative `rx` rolls forward (+Y)",
            "exactly 3 or 6 values",
            "`0 → 720` is two full turns",
            "spin(\"run\", \"Prop\", axis=y, rpm=600, duration=2.4)",
            "`r0` at −Z",
            "XY plane",
            "act about the origin",
            "`render --view right` puts +Y on the right",
        ] {
            assert!(section.contains(needle), "{file}: Rig conventions is missing {needle:?}");
        }
    }
}

#[test]
fn positive_rx_turns_y_toward_z_about_the_head_whatever_the_bone_points() {
    let s = eval(
        "bone(\"Fwd\", \"\", (0, 0, 0), (0, 1, 0))\n\
         bone(\"Up\", \"\", (5, 0, 0), (5, 0, 1))\n\
         bone(\"Side\", \"\", (0, 3, 0), (1, 3, 0))\n\
         pose(\"p\", \"Fwd\", (90, 0, 0), \"Up\", (90, 0, 0), \"Side\", (90, 0, 0))",
    );
    let bones = s.rig.posed_bones(&pose(&s, "p", 0.0)).unwrap();
    let tail = |n: &str| bones.iter().find(|b| b.0 == n).unwrap().2;
    assert!(close(tail("Fwd"), [0.0, 0.0, 1.0]), "+Y -> +Z: {:?}", tail("Fwd"));
    assert!(close(tail("Up"), [5.0, -1.0, 0.0]), "+Z -> -Y: {:?}", tail("Up"));
    // A bone along X does not move under rx: the turn is about world X at its head.
    assert!(close(tail("Side"), [1.0, 3.0, 0.0]), "{:?}", tail("Side"));
}

#[test]
fn wheels_along_x_roll_forward_with_negative_rx() {
    let s = eval(
        "wl = box(0.05, 0.05, 0.05, at=(-0.6, 0, 0.6))\n\
         wr = box(0.05, 0.05, 0.05, at=(0.6, 0, 0.6))\n\
         bone(\"WheelL\", \"\", (-0.5, 0, 0.3), (-0.7, 0, 0.3))\n\
         bone(\"WheelR\", \"\", (0.5, 0, 0.3), (0.7, 0, 0.3))\n\
         bind(\"wl\", \"WheelL\")\n\
         bind(\"wr\", \"WheelR\")\n\
         key(\"drive\", 1, \"WheelL\", (-90, 0, 0), \"WheelR\", (-90, 0, 0))",
    );
    // The top of each wheel (z = 0.6) moves to the front (+Y) at axle height.
    let (mesh, _) = s.rig.posed_mesh(&s, &pose(&s, "drive", 1.0)).unwrap();
    let b = mesh.aabb();
    assert!((b.min.y - 0.275).abs() < 1e-6 && (b.max.y - 0.325).abs() < 1e-6, "{b:?}");
    assert!((b.min.z - 0.275).abs() < 1e-6 && (b.max.z - 0.325).abs() < 1e-6, "{b:?}");
}

#[test]
fn keys_take_three_or_six_values() {
    for bad in ["(1, 2)", "(1, 2, 3, 4)", "(1, 2, 3, 4, 5, 6, 7)"] {
        let mut s = Scene::new();
        let src = format!("bone(\"A\", \"\", (0, 0, 0), (0, 0, 1))\nkey(\"c\", 0, \"A\", {bad})");
        assert!(eval_script(&mut s, Dialect::Pipe, &src).is_err(), "{bad} must be refused");
    }
    let s = eval("bone(\"Arm\", \"\", (0, 0, 0), (0, 0, 1))\nkey(\"lift\", 0.5, \"Arm\", (0, 0, 0, 0, 0, 0.2))");
    let bones = s.rig.posed_bones(&pose(&s, "lift", 0.5)).unwrap();
    assert!(close(bones[0].1, [0.0, 0.0, 0.2]), "offset moves the head: {:?}", bones[0].1);
}

#[test]
fn primitive_orientation_notes_hold() {
    let s = eval("c = cone(1, 0, 2)\nt = torus(1, 0.1)\nw = torus(1, 0.1) | rot(90, 0, 0)\nm = cyl(0.3, 0.1) | rot(0, 90, 0) | move(1, 0, 0.3)\nr = box(0.2, 0.2, 0.2, at=(1, 0, 0)) | rot(0, 0, 90)");
    let bb = |n: &str| s.get_part(n).unwrap().aabb();
    let c = bb("c");
    assert!((c.min.z + 1.0).abs() < 1e-9 && (c.max.z - 1.0).abs() < 1e-9, "cone centred: {c:?}");
    let low = s.get_part("c").unwrap().verts.iter().filter(|v| v.z < -0.99).map(|v| v.x.hypot(v.y)).fold(0.0, f64::max);
    assert!((low - 1.0).abs() < 1e-6, "r0 sits at -Z, got radius {low}");
    let t = bb("t");
    assert!((t.max.z - 0.1).abs() < 1e-9 && t.max.x > 1.0 && t.max.y > 1.0, "torus in XY: {t:?}");
    let w = bb("w");
    assert!(w.max.y.abs() < 0.11 && w.max.z > 1.0, "rot(90,0,0) stands the rim in XZ: {w:?}");
    let m = bb("m");
    assert!((m.min.x - 0.95).abs() < 1e-6 && (m.max.x - 1.05).abs() < 1e-6, "built, rotated, moved: {m:?}");
    let r = bb("r");
    assert!((r.min.y - 0.9).abs() < 1e-6 && r.max.x.abs() < 0.11, "rot turns about the origin: {r:?}");
}

#[test]
fn right_view_puts_plus_y_on_the_right() {
    let dir = std::env::temp_dir().join(format!("sculta-conv-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("lr.sculta");
    std::fs::write(
        &script,
        "plus = box(0.4, 0.4, 0.4, at=(0, 1, 0)) | mat(\"red\", color=(1, 0, 0))\n\
         minus = box(0.4, 0.4, 0.4, at=(0, -1, 0)) | mat(\"blue\", color=(0, 0, 1))\n",
    )
    .unwrap();
    let png = dir.join("right.png");
    let run = Command::new(env!("CARGO_BIN_EXE_sculta"))
        .args(["render", "--scene", "--view", "right", "--size", "256", "-o"])
        .arg(&png)
        .arg(&script)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let img = sculta_cine::sky::decode_image(&std::fs::read(&png).unwrap(), false).unwrap();
    let mean_x = |red: bool| {
        let (mut sum, mut n) = (0.0, 0.0);
        for (i, p) in img.px.iter().enumerate() {
            let hit = if red { p[0] > 2.0 * p[2] + 0.05 } else { p[2] > 2.0 * p[0] + 0.05 };
            if hit {
                sum += (i % img.w) as f64;
                n += 1.0;
            }
        }
        assert!(n > 0.0, "no {} pixels", if red { "red" } else { "blue" });
        sum / n
    };
    let (red, blue) = (mean_x(true), mean_x(false));
    assert!(red > blue && red > img.w as f64 / 2.0, "+Y (red) at x={red:.0}, -Y (blue) at x={blue:.0}");
}
