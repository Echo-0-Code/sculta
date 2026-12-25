//! Error-path repair: a failed Sculta-Pipe eval ends with a verified `; fix: <line>`.
//!
//! These cases are idioms that agents bring from OpenSCAD, CadQuery, build123d and bpy
//! when they have not read the spec. Every fix shown must itself evaluate.

use sculta_core::Scene;
use sculta_lang::{eval_script, Dialect};

fn scene() -> Scene {
    let mut s = Scene::new();
    s.strict_manifold = true;
    s
}

fn err(src: &str) -> String {
    match eval_script(&mut scene(), Dialect::Pipe, src) {
        Ok(_) => panic!("expected an error for: {src}"),
        Err(e) => e,
    }
}

/// The single-line fix, checked to evaluate on its own.
fn fix(src: &str) -> String {
    let e = err(src);
    let fixed = e
        .rsplit_once("; fix: ")
        .map(|(_, f)| f.to_string())
        .unwrap_or_else(|| panic!("no fix for {src:?}: {e}"));
    assert!(
        !e.contains("accepted:"),
        "fix shown with the full name list: {e}"
    );
    eval_script(&mut scene(), Dialect::Pipe, &fixed)
        .unwrap_or_else(|e2| panic!("fix {fixed:?} does not evaluate: {e2}"));
    fixed
}

#[test]
fn foreign_idioms_get_a_working_corrected_line() {
    let cases = [
        (
            "p = box(4,2,0.4).cut(cyl(0.5,1))",
            "p = box(4,2,0.4) | cut(cyl(0.5,1))",
        ),
        (
            "p = box(4,2,0.4) - cyl(0.5,1)",
            "p = box(4,2,0.4) | cut(cyl(0.5,1))",
        ),
        (
            "p = box(1,1,1) + sphere(0.7)",
            "p = box(1,1,1) | add(sphere(0.7))",
        ),
        (
            "p = difference(box(4,2,0.4), cyl(0.5,1))",
            "p = cut(box(4,2,0.4), cyl(0.5,1))",
        ),
        ("p = cube(4,2,0.4)", "p = box(4,2,0.4)"),
        (
            "p = box(4,2,0.4) | fillet(0.1)",
            "p = box(4,2,0.4) | bevel(all, 0.1, segs=3)",
        ),
        (
            "p = box(4,2,0.4) | chamfer(0.1)",
            "p = box(4,2,0.4) | bevel(all, 0.1)",
        ),
        (
            "p = box(1,1,1) | rotate([0,0,45])",
            "p = box(1,1,1) | rotate(0,0,45)",
        ),
        (
            "p = box(1,1,1) | color(\"red\")",
            "p = box(1,1,1) | color(1, 0, 0)",
        ),
        ("p = box(4,2,0.4, center=true)", "p = box(4,2,0.4)"),
        ("p = cyl(1, 2, $fn=64)", "p = cyl(1, 2, segs=64)"),
        (
            "p = box(1,1,1) // base plate",
            "p = box(1,1,1) # base plate",
        ),
        (
            "p = box(1,1,1) | bevel(all, 0.1, wdth=0.05)",
            "p = box(1,1,1) | bevel(all, 0.1, width=0.05)",
        ),
        // Several problems on one line are fixed together.
        (
            "p = cube([4,2,0.4], center=true).cut(cylinder(r=0.5, h=1))",
            "p = box(4,2,0.4) | cut(cylinder(r=0.5, h=1))",
        ),
    ];
    for (src, want) in cases {
        assert_eq!(fix(src), want, "for {src:?}");
    }
}

#[test]
fn fixes_continue_down_the_script_and_report_what_remains() {
    let e = err("import cadquery as cq\np = cube(1,2,3)\nq = p | fillet(0.1)\nr = q | hole(0.2)");
    assert!(e.contains("; fix line 1: delete line 1"), "{e}");
    assert!(e.contains("; fix line 2: p = box(1,2,3)"), "{e}");
    assert!(
        e.contains("; fix line 3: q = p | bevel(all, 0.1, segs=3)"),
        "{e}"
    );
    assert!(
        e.contains("; next: line 4: | hole(): unknown pipeline op 'hole' (no hole op"),
        "{e}"
    );
    assert!(e.contains("note: box is centered on the origin"), "{e}");
}

#[test]
fn no_fix_without_verification_and_hints_for_blocks() {
    // A CadQuery workplane chain does not lower to one Pipe line: no fix is invented.
    let e = err("p = cq.Workplane(\"XY\").box(4,2,0.4).faces(\">Z\").hole(1.0)");
    assert!(!e.contains("fix"), "{e}");
    let e = err("for i in range(4):\n    p = box(1,1,1)");
    assert!(e.contains("hint: no for-blocks"), "{e}");
    let e = err("difference() { cube([4,2,0.4]); cylinder(r=0.5, h=1); }");
    assert!(e.contains("hint: no { } blocks"), "{e}");
    // Meaning beats spelling: `cube` is not offered as `tube`, `hole` not as `move`.
    let e = err("p = box(1,1,1) | hole(0.5)");
    assert!(
        e.contains("no hole op") && !e.contains("'move'") && !e.contains("accepted:"),
        "{e}"
    );
}

#[test]
fn repair_does_not_touch_the_scene_or_working_scripts() {
    let mut s = scene();
    eval_script(&mut s, Dialect::Pipe, "base = box(2,2,1)\nw = 3").unwrap();
    let before = s.part_names();
    // The repair evaluates patched scripts on a copy; the failed eval still rolls back fully.
    let e = eval_script(
        &mut s,
        Dialect::Pipe,
        "extra = cube(w,1,1)\nbase = base - cyl(0.2, 2)",
    )
    .unwrap_err();
    assert!(
        e.contains("fix line 1: extra = box(w,1,1)")
            && e.contains("fix line 2: base = base | cut(cyl(0.2, 2))"),
        "{e}"
    );
    let after = s.part_names();
    assert_eq!(before, after);
    assert_eq!(s.get_part("base").unwrap().faces.len(), 6);
    assert_eq!(s.get_scalar("w"), Some(3.0));
}

#[test]
fn trying_a_fix_never_reads_files_and_does_not_blame_them() {
    let dir = std::env::temp_dir().join(format!("sculta_fix_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("secret.obj");
    std::fs::write(&file, "not a mesh").unwrap();
    let mut s = scene();
    for name in [file.display().to_string().replace('\\', "/"), "missing.obj".into()] {
        let src = format!("part = cube(1,2,3)\nother = load(\"{name}\")\nmore = cube(1,1,1)");
        let e = eval_script(&mut s, Dialect::Pipe, &src).unwrap_err();
        // The same whether the file is there or not, and nothing about a sandbox.
        assert!(e.ends_with("; fix: part = box(1,2,3)"), "{e}");
        // Where files are off limits for real, that is the next error.
        let mut closed = scene();
        closed.allow_fs_import = false;
        let e = eval_script(&mut closed, Dialect::Pipe, &src).unwrap_err();
        assert!(e.contains("fix: part = box(1,2,3); next: line 2: ") && e.contains("filesystem import disabled"), "{e}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(s.allow_fs_import && s.part_names().is_empty());
}

#[test]
fn a_heavy_script_does_not_run_through_to_check_a_fix() {
    let heavy: String = (0..400).map(|i| format!("b{i} = icosphere(1) | subsurf(3)\n")).collect();
    let mut s = scene();
    let t = std::time::Instant::now();
    eval_script(&mut s, Dialect::Pipe, &heavy).unwrap();
    let whole = t.elapsed();
    let t = std::time::Instant::now();
    let e = err(&format!("p = cube(1,2,3)\n{heavy}"));
    let checked = t.elapsed();
    assert!(e.ends_with("; fix: p = box(1,2,3)"), "{e}");
    assert!(checked.as_secs_f64() < 1.5 || checked < whole / 2, "{checked:?}, the whole script {whole:?}");
}

#[test]
fn names_the_language_has_are_not_called_foreign() {
    for src in ["p = box(1,1,1) | hull()", "p = box(1,1,1) | cut(cyl(0.2,2)) | hull()"] {
        eval_script(&mut scene(), Dialect::Pipe, src).unwrap();
    }
    let e = err("p = hull(box(1,1,1), 3)");
    assert!(!e.contains("no hull op"), "{e}");
}

#[test]
fn a_stray_character_does_not_hide_mistakes_further_up() {
    let e = err("import cadquery as cq\np = cube([4,2,0.4], center=true).cut(cylinder(r=0.5, h=1))\nq = p | fillet(0.05)");
    assert!(e.contains("; fix line 1: delete line 1"), "{e}");
    assert!(e.contains("; fix line 2: p = box(4,2,0.4) | cut(cylinder(r=0.5, h=1))"), "{e}");
    assert!(e.ends_with("; fix line 3: q = p | bevel(all, 0.05, segs=3)"), "{e}");
    // Without a way past line 1, what line 2 would become is not known to work, so it is not shown.
    let e = err("p = box(1,1,1) | hole(0.2)\nq = p.cut(cyl(0.1,2))");
    assert!(e.starts_with("line 2: ") && !e.contains("fix"), "{e}");
    // A fix for another line than the one the error names says which.
    let e = err("a = cube(1,1,1)\nb = a | hole(1)\nc = a.cut(cyl(0.1,2))");
    assert!(e.contains("; fix line 1: a = box(1,1,1); next: line 2: "), "{e}");
}
