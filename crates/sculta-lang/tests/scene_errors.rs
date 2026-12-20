//! A strict failure names the part, its source line and the list item that failed (#95).

use sculta_core::Scene;
use sculta_lang::{eval_script_typed, Dialect, LangError};

/// Three items; the third touches the first a hair off flush, which only a shifted tool joins
/// (the NEAR contact of tool_nudge_warning.rs). The second is away from both.
const STAYS: &str = "[box(2, 2, 2), box(0.5, 0.5, 0.5, at=(0, -1, 0)), \
                     box(1, 1, 1) | rot(0, 0, 0.0000001) | move(1.499999, 1, 1.5)]";

fn strict_err(src: &str) -> LangError {
    let mut s = Scene::new();
    s.strict_manifold = true;
    let err = eval_script_typed(&mut s, Dialect::Pipe, src).expect_err("must fail strict");
    assert!(s.part_names().is_empty(), "rolled back");
    err
}

fn assert_names(err: &LangError, part: &str, line: usize, item: &str) {
    let text = err.to_string();
    match err {
        LangError::InvariantViolation { part: p, .. } => assert_eq!(p, part, "{text}"),
        LangError::Message(_) => panic!("not an invariant violation: {text}"),
    }
    assert!(text.starts_with(&format!("line {line}: '{part}'")), "{text}");
    assert!(text.contains(item), "{text}");
    assert!(text.contains("SCULTA_BOOLEAN_APPROXIMATE"), "{text}");
    assert!(!text.contains("'scene'"), "{text}");
}

#[test]
fn shared_endpoint_stays_name_the_part_line_and_item() {
    let src = format!(
        "def steel(p) = p | mat(\"steel\", metallic=0.9)\n\
         mast = cyl(0.042, 5.4, at=(0, 1.1, 2.6))\n\
         \n\
         stays = steel({STAYS})\n\
         hull = box(1, 1, 1)\n"
    );
    let err = strict_err(&src);
    assert_names(&err, "stays", 4, "list item 3 of 3 needs a shifted tool to join items 1-2");
    assert!(err.to_string().contains("via line 1: pipe into 'mat'"), "{err}");
}

#[test]
fn union_call_and_piped_list_name_the_part() {
    let err = strict_err(&format!("a = box(1, 1, 1)\nstays = union({STAYS})\n"));
    assert_names(&err, "stays", 2, "list item 3 of 3");
    let err = strict_err(&format!("rig = {STAYS} | mat(\"steel\")\n"));
    assert_names(&err, "rig", 1, "list item 3 of 3");
}

#[test]
fn permissive_mode_keeps_the_part_and_warns_with_its_name() {
    let mut s = Scene::new();
    s.strict_manifold = false;
    let obs = eval_script_typed(&mut s, Dialect::Pipe, &format!("stays = union({STAYS})\n")).expect("permissive");
    assert!(s.part_names().contains(&"stays".to_string()));
    let text = format!("{obs:?}");
    assert!(text.contains("line 1: stays = [list union]: SCULTA_BOOLEAN_APPROXIMATE"), "{text}");
}
