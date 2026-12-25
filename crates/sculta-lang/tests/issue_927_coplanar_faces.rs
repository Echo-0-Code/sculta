//! #927: lint warns when differently coloured parts share a plane facing the same way.

use sculta_core::invariants::{LintFinding, LintOptions};
use sculta_core::scene::Scene;
use sculta_lang::{eval_script, Dialect};

fn coplanar(src: &str) -> Vec<LintFinding> {
    let mut scene = Scene::new();
    eval_script(&mut scene, Dialect::Pipe, src).expect("eval");
    let mut findings = scene.lint(LintOptions::default()).findings;
    findings.retain(|f| f.code == "COPLANAR_FACES");
    findings
}

const RED: &str = "mat(\"r\", color=(0.8,0.1,0.1))";
const BLUE: &str = "mat(\"b\", color=(0.1,0.1,0.8))";

fn repro(post_x: f64) -> String {
    format!(
        "units(\"m\")\n\
         wall = box(4, 0.3, 3, at=(0,0,1.5)) | {RED}\n\
         post = box(0.3, 0.4, 3.02, at=({post_x},0,1.5)) | {BLUE}"
    )
}

#[test]
fn flush_trim_is_reported_with_its_exact_area_and_offset_trim_is_not() {
    let found = coplanar(&repro(1.85));
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].part, "post<->wall");
    assert!(
        found[0]
            .message
            .starts_with("0.90 m2 shared in a plane facing +x near (2.000, 0.000, 1.500)"),
        "{}",
        found[0].message
    );
    assert!(coplanar(&repro(1.87)).is_empty());
}

#[test]
fn stacked_equal_coloured_and_barely_overlapping_parts_are_clean() {
    let stacked = format!("a = box(2,2,1) | {RED}\nb = box(2,2,1, at=(0,0,1)) | {BLUE}");
    assert!(coplanar(&stacked).is_empty());
    let same = format!("a = box(2,2,1) | {RED}\nb = box(1,3,1) | {RED}");
    assert!(coplanar(&same).is_empty());
    // A 0.0002 x 1 sliver of top, bottom and end faces.
    let sliver = format!("a = box(2,1,1) | {RED}\nb = box(2,1,1, at=(1.9998,0,0)) | {BLUE}");
    assert!(coplanar(&sliver).is_empty());
}

#[test]
fn holes_and_concave_faces_count_only_their_surface() {
    // The small box's top lies wholly inside the plate's hole: nothing is shared.
    let in_hole = format!(
        "plate = box(10,10,1) | cut(box(6,6,3)) | {RED}\n\
         plug = box(4,4,1) | {BLUE}"
    );
    assert!(coplanar(&in_hole).is_empty(), "{:?}", coplanar(&in_hole));
    // An L-shaped top (area 12) against a square covering its notch and one unit of each arm.
    let l = format!(
        "l = extrude2d([(0,0),(4,0),(4,2),(2,2),(2,4),(0,4)], 0, 1) | {RED}\n\
         s = extrude2d([(1,1),(3,1),(3,3),(1,3)], 0.5, 1) | {BLUE}"
    );
    let found = coplanar(&l);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0]
            .message
            .starts_with("3.00 m2 shared in a plane facing +z"),
        "{}",
        found[0].message
    );
}

#[test]
fn many_pairs_are_capped_at_five_findings() {
    let mut src = format!("base = box(40,1,1) | {RED}\n");
    for i in 0..8 {
        src.push_str(&format!(
            "p{i} = box(1,2,1, at=({},0,0)) | {BLUE}\n",
            i * 4 - 14
        ));
    }
    let found = coplanar(&src);
    assert_eq!(found.len(), 5, "{found:?}");
    assert!(
        found[4].message.ends_with("; 3 more part pairs not listed"),
        "{}",
        found[4].message
    );
}
