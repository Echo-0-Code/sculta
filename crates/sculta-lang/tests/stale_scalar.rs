//! Reassigning a variable to a non-number must not leave the old number for the next eval.

use sculta_core::Scene;
use sculta_lang::{eval_script, Dialect};

fn eval(s: &mut Scene, src: &str) -> Result<(), String> {
    eval_script(s, Dialect::Pipe, src).map(|_| ())
}

#[test]
fn a_reassigned_variable_does_not_come_back_as_its_old_number() {
    for value in ["(1, 2, 3)", "[1, 2]", "\"tall\"", "[box(1,1,1)]"] {
        let mut s = Scene::new();
        eval(&mut s, "wide = 10").unwrap();
        eval(&mut s, &format!("wide = {value}")).unwrap();
        assert_eq!(s.get_scalar("wide"), None, "{value}");
        let err = eval(&mut s, "b = box(wide, 1, 1)").unwrap_err();
        assert!(err.contains("unknown identifier 'wide'"), "{value}: {err}");
    }
}

#[test]
fn a_failed_eval_keeps_the_old_number() {
    let mut s = Scene::new();
    eval(&mut s, "wide = 10").unwrap();
    eval(&mut s, "wide = [1, 2]\ny = nope").unwrap_err();
    assert_eq!(s.get_scalar("wide"), Some(10.0));
}
