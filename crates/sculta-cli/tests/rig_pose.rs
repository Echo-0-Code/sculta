#![allow(clippy::unwrap_used, reason = "test helpers outside #[test] functions unwrap too")]

use std::path::PathBuf;
use std::process::Command;

const SCRIPT: &str = r#"
base = box(1, 1, 0.2, at=(0, 0, 0.1))
arm = box(0.2, 0.2, 1.0, at=(0, 0, 0.7)) | mat("red", color=(0.9, 0.2, 0.2))
bone("Base", "", (0, 0, 0), (0, 0, 0.2))
bone("Arm", "Base", (0, 0, 0.2), (0, 0, 1.2))
bind("base", "Base")
bind("arm", "Arm")
pose("lean", "Arm", (0, 90, 0))
key("swing", 0.0, "Arm", (0, 0, 0))
key("swing", 1.0, "Arm", (0, 90, 0))
"#;

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sculta-rig-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn sculta(args: &[&str], script: &str) -> std::process::Output {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let file = tmp(&format!("model{}.sculta", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::write(&file, script).unwrap();
    Command::new(env!("CARGO_BIN_EXE_sculta")).args(args).arg(&file).output().unwrap()
}

fn render(args: &[&str], png: &str) -> Vec<u8> {
    let out = tmp(png);
    let _ = std::fs::remove_file(&out);
    let mut a = vec!["render", "--size", "256", "--view", "front", "-o", out.to_str().unwrap()];
    a.extend_from_slice(args);
    let run = sculta(&a, SCRIPT);
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    std::fs::read(out).unwrap()
}

#[test]
fn pose_changes_the_picture_and_rest_matches_the_static_scene() {
    let rest = render(&["--pose", "rest"], "rest.png");
    let lean = render(&["--pose", "lean"], "lean.png");
    let none = render(&["--scene"], "static.png");
    assert_ne!(rest, lean);
    assert_eq!(rest, none, "rest pose must equal the unposed scene render");
}

#[test]
fn clip_time_interpolates_and_sheet_is_one_wider_png() {
    let end = render(&["--pose", "swing", "--time", "1"], "end.png");
    let lean = render(&["--pose", "lean"], "lean2.png");
    assert_eq!(end, lean);
    let sheet = render(&["--pose", "swing", "--frames", "3"], "sheet.png");
    let single = render(&["--pose", "lean"], "single.png");
    let width = |b: &[u8]| u32::from_be_bytes([b[16], b[17], b[18], b[19]]);
    assert_eq!(width(&single), 256);
    assert_eq!(width(&sheet), 3 * (256 / 3), "three equal cells across");
    assert_ne!(sheet, single);
}

#[test]
fn rig_json_and_pose_file_work() {
    let rig = tmp("rig.json");
    std::fs::write(
        &rig,
        r#"{"bones":[{"name":"Base","parent":"","head":[0,0,0],"tail":[0,0,0.2]},
                     {"name":"Arm","parent":"Base","head":[0,0,0.2],"tail":[0,0,1.2]}],
            "bind":{"base":"Base","arm":"Arm"}}"#,
    )
    .unwrap();
    let pose = tmp("pose.json");
    std::fs::write(&pose, r#"{"Arm":[0,90,0]}"#).unwrap();
    let bare = "base = box(1, 1, 0.2, at=(0, 0, 0.1))\narm = box(0.2, 0.2, 1.0, at=(0, 0, 0.7))\n";
    let out = tmp("json.png");
    let run = sculta(
        &["render", "--view", "front", "--rig", rig.to_str().unwrap(), "--pose", pose.to_str().unwrap(), "-o", out.to_str().unwrap()],
        bare,
    );
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert!(out.exists());
}

#[test]
fn errors_are_usage_or_script_errors() {
    let bad = |args: &[&str]| {
        let out = tmp("bad.png");
        let mut a = vec!["render", "-o", out.to_str().unwrap()];
        a.extend_from_slice(args);
        sculta(&a, SCRIPT)
    };
    let unknown = bad(&["--pose", "nope"]);
    assert_eq!(unknown.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("unknown pose or clip 'nope'"));
    assert_eq!(bad(&["--pose", "lean", "--frames", "3"]).status.code(), Some(1)); // not a clip
    assert_eq!(bad(&["--time", "1"]).status.code(), Some(2)); // needs --pose
    let no_rig = sculta(&["render", "--pose", "x", "-o", tmp("n.png").to_str().unwrap()], "a = box(1,1,1)\n");
    assert!(String::from_utf8_lossy(&no_rig.stderr).contains("no rig"));
}

#[test]
fn rest_pose_glb_export_is_unchanged_by_a_rig() {
    let with = tmp("with.glb");
    let without = tmp("without.glb");
    let plain: String = SCRIPT.lines().filter(|l| l.starts_with("base") || l.starts_with("arm")).collect::<Vec<_>>().join("\n");
    assert!(sculta(&["eval", "--scene", "-o", with.to_str().unwrap()], SCRIPT).status.success());
    assert!(sculta(&["eval", "--scene", "-o", without.to_str().unwrap()], &plain).status.success());
    assert_eq!(std::fs::read(with).unwrap(), std::fs::read(without).unwrap());
}

/// A catapult whose shot flies 60 m downrange in its release clip (#96).
const CATAPULT: &str = r#"
frame = box(1.2, 2.0, 0.4, at=(0, 0, 0.2)) | mat("green", color=(0.1, 0.8, 0.1))
arm = box(0.15, 1.8, 0.15, at=(0, 0, 1.0)) | mat("wood", color=(0.5, 0.35, 0.2))
shot = sphere(0.15, segs=12, at=(0, -0.9, 1.2)) | mat("stone", color=(0.1, 0.1, 0.9))
bone("Root", "", (0, 0, 0), (0, 0, 0.4))
bone("Arm", "Root", (0, 0, 1.0), (0, -0.9, 1.0))
bone("Shot", "Root", (0, -0.9, 1.2), (0, -0.9, 1.4))
bind("frame", "Root")
bind("arm", "Arm")
bind("shot", "Shot")
key("release", 0, "Arm", (0, 0, 0), "Shot", (0, 0, 0))
key("release", 1, "Arm", (-80, 0, 0), "Shot", (0, 0, 0, 0, 60, 20))
"#;

/// Green (frame) pixels of each cell of a decoded sheet: runs of columns holding green pixels,
/// left to right (cells are separated by a gap).
fn green_per_cell(png: &[u8], cols: usize) -> Vec<usize> {
    let cells = green_runs(png);
    assert_eq!(cells.len(), cols, "expected {cols} green blobs, got {cells:?}");
    cells
}

fn green_runs(png: &[u8]) -> Vec<usize> {
    let img = sculta_cine::sky::decode_image(png, false).unwrap();
    let mut per_column = vec![0usize; img.w];
    for (i, p) in img.px.iter().enumerate() {
        if p[1] > 2.0 * p[0] + 0.05 && p[1] > 2.0 * p[2] + 0.05 {
            per_column[i % img.w] += 1;
        }
    }
    let mut cells = Vec::new();
    let mut run = 0;
    for &n in per_column.iter().chain([&0]) {
        if n > 0 {
            run += n;
        } else if run > 0 {
            cells.push(run);
            run = 0;
        }
    }
    cells
}

fn catapult_sheet(extra: &[&str], png: &str) -> Vec<u8> {
    let out = tmp(png);
    let _ = std::fs::remove_file(&out);
    let mut a = vec!["render", "--view", "right", "--pose", "release", "--frames", "4", "--cols", "4", "--size", "512"];
    a.extend_from_slice(extra);
    a.extend_from_slice(&["-o", out.to_str().unwrap()]);
    let run = sculta(&a, CATAPULT);
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    std::fs::read(out).unwrap()
}

#[test]
fn frame_to_rest_keeps_the_machine_the_same_size_in_every_cell() {
    let union: usize = green_runs(&catapult_sheet(&[], "union_sheet.png")).iter().sum();
    let rest = green_per_cell(&catapult_sheet(&["--frame-to", "rest"], "rest_sheet.png"), 4);
    // The frame never moves, so with a fixed camera it covers the same pixels in every cell
    // (to within 3%: cells sit at sub-pixel offsets).
    assert!(rest.iter().all(|&n| n > 0 && n.abs_diff(rest[0]) * 33 < rest[0]), "rest framing: {rest:?}");
    // Framed on all cells, the 60 m throw shrinks the machine to a speck.
    assert!(rest[0] > 20 * (union / 4).max(1), "rest {rest:?} vs union total {union}");
    let boxed = green_per_cell(&catapult_sheet(&["--frame-to", "-0.6,-1,0,0.6,1,1.9"], "box_sheet.png"), 4);
    assert!(boxed.iter().all(|&n| n > 0 && n.abs_diff(boxed[0]) * 33 < boxed[0]), "box framing: {boxed:?}");
    let default = catapult_sheet(&[], "union3_sheet.png");
    assert_eq!(catapult_sheet(&["--frame-to", "union"], "union2_sheet.png"), default, "union is the default");
}

#[test]
fn frame_to_rejects_bad_values() {
    let out = tmp("bad_frame.png");
    for bad in ["sideways", "1,2,3", "0,0,0,1,1,nan"] {
        let run = sculta(&["render", "--pose", "release", "--frames", "2", "--frame-to", bad, "-o", out.to_str().unwrap()], CATAPULT);
        assert_eq!(run.status.code(), Some(2), "{bad}: {}", String::from_utf8_lossy(&run.stderr));
    }
}
