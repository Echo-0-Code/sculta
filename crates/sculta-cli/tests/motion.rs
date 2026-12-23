//! `sculta motion list|show|mannequin`.
#![allow(clippy::unwrap_used, reason = "test helpers outside #[test] functions unwrap too")]

use std::process::{Command, Output};

fn sculta(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sculta")).args(args).output().unwrap()
}

fn text(out: &Output) -> String {
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn list_filters_by_every_word() {
    let walks = text(&sculta(&["motion", "list", "kaykit/", "walking"]));
    assert!(walks.contains("kaykit/Walking_A") && !walks.contains("ual1/"), "{walks}");
    let json: serde_json::Value = serde_json::from_str(&text(&sculta(&["motion", "list", "jog", "--json"]))).unwrap();
    assert_eq!(json[0]["name"], "ual1/Jog_Fwd");
    assert_eq!(json[0]["loops"], true);
    assert!(!sculta(&["motion", "list", "zzz"]).status.success());
}

#[test]
fn a_mannequin_with_a_clip_renders_exports_and_lists() {
    let dir = std::env::temp_dir().join(format!("sculta-motion-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |n: &str| dir.join(n).to_str().unwrap().to_string();
    let (sheet, script, glb) = (file("sheet.png"), file("hero.sculta"), file("hero.glb"));
    let shown = text(&sculta(&["motion", "show", "ual1/Walk,kaykit/Throw", "--frames", "3", "-o", &sheet]));
    assert!(shown.contains("6 cells, 3 per row"), "{shown}");
    assert!(std::fs::metadata(&sheet).unwrap().len() > 5000);

    let mannequin = text(&sculta(&["motion", "mannequin"]));
    std::fs::write(&script, format!("{mannequin}\nmotion(\"walk\", \"ual1/Walk\")\n")).unwrap();
    text(&sculta(&["eval", "--rigged", "--out", &glb, &script]));
    assert!(text(&sculta(&["motion", "list", &glb])).starts_with("walk"));
    text(&sculta(&["motion", "show", &glb, "--on", &script, "--frames", "2", "-o", &sheet]));
    let bad = sculta(&["motion", "show", &glb, "--from", "run", "-o", &sheet]);
    assert!(String::from_utf8_lossy(&bad.stderr).contains("have: walk"));
}

#[test]
fn the_topic_lists_the_clips() {
    let spec = text(&sculta(&["spec", "--topic", "motion"]));
    assert!(spec.contains("motion(\"walk\"") && spec.contains("Walking_A*") && spec.contains("CC0"));
}
