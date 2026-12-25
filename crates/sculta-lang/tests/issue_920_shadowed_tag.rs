//! #920: `sheet` tags its large faces `front` and `back`, but those words select the -y and +y
//! sides. The bare word now warns when it picks other faces than the tag.

use sculta_core::Scene;
use sculta_lang::{eval_script, Dialect};

const GRID: &str = "_g = [[(0.1*i, 0.1*j, 0) for j in range(5)] for i in range(5)]\n";

fn warnings(body: &str) -> Vec<String> {
    let mut s = Scene::new();
    s.strict_manifold = false;
    let src = format!("{GRID}{body}");
    let obs = eval_script(&mut s, Dialect::Pipe, &src).unwrap_or_else(|e| panic!("{body}: {e}"));
    obs.warnings.into_iter().filter(|w| w.contains("not the faces tagged")).collect()
}

/// Every op that reads a face or edge selector, with `SEL` standing for the direction word.
const OPS: &[&str] = &[
    "a = BASE | extrude(SEL, 0.05)",
    "a = BASE | extrude(faces=SEL, dist=0.05)",
    "a = extrude(BASE, SEL, 0.05)",
    "a = BASE | inset(SEL, 0.005)",
    "a = BASE | bevel(between(SEL, rim), 0.006)",
    "a = BASE | bevel(edges=between(SEL, rim), w=0.006)",
    "a = BASE | bevel(\"between:SEL,rim\", 0.006)",
    "a = BASE | bevel(\"on:SEL\", 0.006)",
    "a = BASE | mat(\"m\", faces=SEL)",
    "a = BASE | vcolor((1, 0, 0), faces=SEL)",
    "a = BASE | unwrap(islands=[SEL])",
];

#[test]
fn every_selector_op_warns_on_a_sheet() {
    for op in OPS {
        for word in ["front", "back"] {
            let body = op.replace("BASE", "sheet(_g, t=0.04)").replace("SEL", word);
            let w = warnings(&body);
            assert_eq!(w.len(), 1, "{body}: {w:?}");
            assert!(w[0].contains(&format!("\"tag:{word}\"")), "{}", w[0]);
        }
    }
}

#[test]
fn explicit_selectors_on_a_sheet_are_silent() {
    for op in OPS {
        // `"tag:front"` asks for the tag, `"-y"` for the direction.
        for sel in ["\"tag:front\"", "\"-y\""] {
            if op.contains("between:") || op.contains("on:") {
                continue;
            }
            let body = op.replace("BASE", "sheet(_g, t=0.04)").replace("SEL", sel);
            // The -y side of a flat sheet is a strip of rim, which some ops reject.
            let mut s = Scene::new();
            s.strict_manifold = false;
            if let Ok(obs) = eval_script(&mut s, Dialect::Pipe, &format!("{GRID}{body}")) {
                assert!(!obs.warnings.iter().any(|w| w.contains("not the faces tagged")), "{body}");
            }
        }
    }
}

#[test]
fn direction_labelled_primitives_stay_silent() {
    let bases = [
        "box(1, 1, 1)",
        "box(1, 1, 1) | rot(0, 0, 90)",
        "box(1, 1, 1) | rot(0, 0, 180)",
        "box(1, 1, 1) | rot(90, 0, 0)",
        "box(1, 1, 1) | rot(17, 23, 31)",
        "box(1, 1, 1) | mirror(y)",
        "box(1, 1, 1) | cut(cyl(0.2, 2)) | rot(0, 0, 90)",
        "box(1, 1, 1) | shell(0.1) | rot(0, 0, 90)",
        // No `front` or `back` tags at all.
        "cyl(0.5, 1)",
        "cone(0.5, 0.2, 1)",
        "sphere(0.5)",
        // A sheet whose `front` tag really is the -y side.
        "sheet([[(0, 0, 0), (1, 0, 0)], [(0, 0, 1), (1, 0, 1)]], t=0.04)",
    ];
    for base in bases {
        for word in ["front", "back"] {
            let body = format!("a = {base} | mat(\"m\", faces={word})");
            let sheet_is_reversed = base.starts_with("sheet") && !warnings(&body).is_empty();
            if sheet_is_reversed {
                // The other winding of the same panel must then be the silent one.
                let flipped = body.replace(
                    "[(0, 0, 0), (1, 0, 0)], [(0, 0, 1), (1, 0, 1)]",
                    "[(1, 0, 0), (0, 0, 0)], [(1, 0, 1), (0, 0, 1)]",
                );
                assert!(warnings(&flipped).is_empty(), "{flipped}");
            } else {
                assert!(warnings(&body).is_empty(), "{body}: {:?}", warnings(&body));
            }
        }
    }
}

#[test]
fn warning_does_not_change_the_selection() {
    let mut s = Scene::new();
    let src = format!("{GRID}a = sheet(_g, t=0.04) | extrude(front, 0.1)");
    let obs = eval_script(&mut s, Dialect::Pipe, &src).unwrap();
    let part = s.get_part("a").unwrap();
    assert!((part.aabb().min.y + 0.1).abs() < 1e-9, "front still means -y");
    assert!(obs.warnings.iter().any(|w| w.contains("line 2 ('a'): extrude()")), "{:?}", obs.warnings);
}
