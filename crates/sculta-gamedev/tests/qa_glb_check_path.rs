//! Regression for the `check` input path. `sculta-gamedev check <file.glb>` (and the MCP
//! `gamedev_check` tool) go through `audit_game_path_or_inline`. That helper must audit a GLB's
//! render parts (dropping colliders and LOD>0 nodes) instead of the merged mesh, and must leave
//! `.sculta` / inline script inputs on the scene path.

use sculta_core::primitives::make_box;
use sculta_core::Scene;
use sculta_gamedev::{
    audit_game_path_or_inline, compile_game_scene, ColliderKind, CompileOptions, GameEngine,
    QaOptions,
};
use std::path::{Path, PathBuf};

fn write_temp(name: &str, bytes: &[u8]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sculta_qa_check_path_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(name);
    std::fs::write(&path, bytes).expect("write temp file");
    path
}

fn path_str(p: &Path) -> &str {
    p.to_str().expect("utf-8 temp path")
}

/// Minimal GLB: a unit cube with its top face (two triangles) removed, so the mesh is open.
fn open_cube_glb() -> Vec<u8> {
    let positions: [f32; 24] = [
        -0.5, -0.5, -0.5, //
        0.5, -0.5, -0.5, //
        0.5, 0.5, -0.5, //
        -0.5, 0.5, -0.5, //
        -0.5, -0.5, 0.5, //
        0.5, -0.5, 0.5, //
        0.5, 0.5, 0.5, //
        -0.5, 0.5, 0.5, //
    ];
    // 12 cube triangles minus the top face (4,5,6 and 4,6,7).
    let indices: [u16; 30] = [
        0, 2, 1, 0, 3, 2, // bottom
        0, 1, 5, 0, 5, 4, // front
        3, 7, 6, 3, 6, 2, // back
        0, 4, 7, 0, 7, 3, // left
        1, 2, 6, 1, 6, 5, // right
    ];
    let mut bin = Vec::with_capacity(96 + 60);
    for f in positions {
        bin.extend_from_slice(&f.to_le_bytes());
    }
    for i in indices {
        bin.extend_from_slice(&i.to_le_bytes());
    }
    let json = format!(
        concat!(
            r#"{{"asset":{{"version":"2.0"}},"scene":0,"scenes":[{{"nodes":[0]}}],"#,
            r#""nodes":[{{"name":"crate","mesh":0}}],"#,
            r#""meshes":[{{"name":"crate","primitives":[{{"attributes":{{"POSITION":0}},"indices":1}}]}}],"#,
            r#""accessors":[{{"bufferView":0,"componentType":5126,"count":8,"type":"VEC3","#,
            r#""min":[-0.5,-0.5,-0.5],"max":[0.5,0.5,0.5]}},"#,
            r#"{{"bufferView":1,"componentType":5123,"count":{},"type":"SCALAR"}}],"#,
            r#""bufferViews":[{{"buffer":0,"byteOffset":0,"byteLength":96,"target":34962}},"#,
            r#"{{"buffer":0,"byteOffset":96,"byteLength":60,"target":34963}}],"#,
            r#""buffers":[{{"byteLength":{}}}]}}"#,
        ),
        indices.len(),
        bin.len()
    );
    let mut json_bytes = json.into_bytes();
    while json_bytes.len() % 4 != 0 {
        json_bytes.push(b' ');
    }
    let total = 12 + 8 + json_bytes.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total);
    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total as u32).to_le_bytes());
    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x4E4F_534Au32.to_le_bytes()); // "JSON"
    glb.extend_from_slice(&json_bytes);
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x004E_4942u32.to_le_bytes()); // "BIN\0"
    glb.extend_from_slice(&bin);
    glb
}

#[test]
fn check_path_glb_with_collider_and_lods_audits_render_parts_only() {
    let mut scene = Scene::new();
    scene
        .set_part("crate", make_box(1.0, 1.0, 1.0, 1))
        .expect("part");
    let mut opts = CompileOptions::for_engine(GameEngine::Godot, "crate");
    opts.lod_ratios = vec![0.5, 0.25];
    opts.collider = Some(ColliderKind::Box);
    let asset = compile_game_scene(&scene, &opts).expect("compile with lods + collider");
    let path = write_temp("lod_col.glb", &asset.glb);

    let report = audit_game_path_or_inline(path_str(&path), &QaOptions::for_engine(GameEngine::Godot))
        .expect("check path audit");
    std::fs::remove_file(&path).ok();

    assert_eq!(report.stats.triangles, 12, "only LOD0 should be counted");
    assert_eq!(report.stats.non_manifold_edges, 0);
    assert!(report.passed, "checks: {:?}", report.checks);
}

#[test]
fn check_path_plain_glb_with_auto_collider_passes_with_render_tri_count() {
    let mut scene = Scene::new();
    scene
        .set_part("crate", make_box(1.0, 1.0, 1.0, 1))
        .expect("part");
    // Default options still emit an auto collider node; it must not leak into the audit.
    let opts = CompileOptions::for_engine(GameEngine::Godot, "crate");
    let asset = compile_game_scene(&scene, &opts).expect("compile");
    let path = write_temp("plain.glb", &asset.glb);

    let report = audit_game_path_or_inline(path_str(&path), &QaOptions::for_engine(GameEngine::Godot))
        .expect("check path audit");
    std::fs::remove_file(&path).ok();

    assert_eq!(report.stats.triangles, 12);
    assert!(report.passed, "checks: {:?}", report.checks);
}

#[test]
fn check_path_open_glb_still_fails_the_gate() {
    let path = write_temp("open_cube.glb", &open_cube_glb());

    let report = audit_game_path_or_inline(path_str(&path), &QaOptions::for_engine(GameEngine::Godot))
        .expect("check path audit");
    std::fs::remove_file(&path).ok();

    assert_eq!(report.stats.triangles, 10);
    assert!(report.stats.boundary_edges > 0, "open mesh must report boundary edges");
    assert!(!report.stats.watertight);
    assert!(!report.passed, "open mesh must FAIL the gate");
}

#[test]
fn check_path_inline_sculta_script_unchanged() {
    let report = audit_game_path_or_inline(
        "box(1.0, 1.0, 1.0) | move(0, 0, 0.5)",
        &QaOptions::for_engine(GameEngine::Godot),
    )
    .expect("inline audit");
    assert_eq!(report.stats.triangles, 12);
    assert!(report.passed, "checks: {:?}", report.checks);
}
