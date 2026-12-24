## Checks that bake_clip.gd leaves a rotated, unevenly scaled node in its own shape. Copy it and
## bake_clip.gd into a Godot project, then:
##   godot --path <project> --headless -s res://test_bake_clip.gd
extends SceneTree


func _initialize() -> void:
	var scene: Node3D = Node3D.new()
	var plank: MeshInstance3D = MeshInstance3D.new()
	plank.name = "Plank"
	plank.mesh = BoxMesh.new()
	plank.rotation_degrees = Vector3(0, 0, 45)
	plank.scale = Vector3(3, 0.5, 1)
	scene.add_child(plank)
	plank.owner = scene
	var packed: PackedScene = PackedScene.new()
	packed.pack(scene)
	ResourceSaver.save(packed, "user://plank.tscn")
	var want: Transform3D = plank.transform
	scene.free()

	var out: String = ProjectSettings.globalize_path("user://plank.glb")
	var bake: String = (get_script() as Script).resource_path.get_base_dir().path_join("bake_clip.gd")
	var args: PackedStringArray = ["--headless", "--fixed-fps", "30", "--path", ProjectSettings.globalize_path("res://"),
			"-s", bake, "--", "--scene", "user://plank.tscn", "--frames", "2", "--out", out]
	DirAccess.remove_absolute(out)
	OS.execute(OS.get_executable_path(), args)
	var doc: GLTFDocument = GLTFDocument.new()
	var state: GLTFState = GLTFState.new()
	if doc.append_from_file(out, state) != OK:
		push_error("test_bake_clip: no output")
		quit(1)
		return
	var baked: Node = doc.generate_scene(state)
	var got: Transform3D = (baked.find_child("Plank", true, false) as Node3D).transform
	baked.free()
	var ok: bool = got.basis.x.distance_to(want.basis.x) < 0.001 and got.basis.y.distance_to(want.basis.y) < 0.001
	print("test_bake_clip: ", "ok" if ok else "FAIL want %s got %s" % [want.basis, got.basis])
	quit(0 if ok else 1)
