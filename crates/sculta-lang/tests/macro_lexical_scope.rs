//! A macro body sees its own parameters and the script's variables, never its caller's locals.
#![allow(clippy::unwrap_used, reason = "a failed unwrap fails the test")]

use sculta_core::Scene;
use sculta_lang::{eval_script, Dialect};

fn scalar(script: &str, name: &str) -> f64 {
    let mut s = Scene::new();
    eval_script(&mut s, Dialect::Pipe, script).unwrap();
    s.get_scalar(name).unwrap()
}

#[test]
fn a_comprehension_variable_does_not_replace_a_global_inside_a_macro() {
    let script = "w = 2\ndef f(a) = a*w\nout = sum([f(1) for w in range(3, 6)])";
    assert_eq!(scalar(script, "out"), 6.0);
}

#[test]
fn a_callers_parameter_does_not_replace_a_global_inside_a_macro() {
    let script = "w = 2\ndef f(a) = a*w\ndef g(w) = f(1)\nout = g(7)";
    assert_eq!(scalar(script, "out"), 2.0);
}

#[test]
fn a_macro_still_sees_its_own_parameters_and_comprehension_variables() {
    let script = "def f(a, b=a*2) = sum([a*i + b for i in range(3)])\nout = sum([f(i) for i in range(2)])";
    assert_eq!(scalar(script, "out"), 9.0);
}

#[test]
fn a_callers_local_is_unknown_inside_a_macro() {
    let mut s = Scene::new();
    let err = eval_script(&mut s, Dialect::Pipe, "def f() = k\nout = [f() for k in range(2)]").unwrap_err();
    assert!(err.contains("unknown identifier 'k'"), "{err}");
}
