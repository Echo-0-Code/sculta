use sculta_core::primitives::make_box;
use sculta_gamedev::{
    compile_game_mesh, generate_godot_tscn, CompileOptions, GameEngine, SocketSpec,
};

#[test]
fn godot_tscn_overrides_use_the_names_godot_gives_imported_nodes() {
    let mesh = make_box(1.0, 1.0, 1.0, 1);
    let mut opts = CompileOptions::for_engine(GameEngine::Godot, "my.kit:a@b/c\"d%e");
    opts.lod_ratios = vec![0.5];
    let asset = compile_game_mesh(&mesh, &opts).expect("compile");
    let sockets = [SocketSpec {
        name: "say \"hi\"".into(),
        position: [0.0; 3],
    }];
    let tscn = generate_godot_tscn(&opts.asset_name, "x.glb", &[], &sockets, &asset.report);
    assert!(tscn.contains("[node name=\"my_kit_a_b_c_d_e\" type=\"StaticBody3D\"]"));
    assert!(tscn.contains(
        "[node name=\"my_kit_a_b_c_d_e_LOD0\" parent=\"Visual/my_kit_a_b_c_d_e_root\"]"
    ));
    assert!(tscn.contains("[node name=\"SOCKET_say \\\"hi\\\"\""));
}
