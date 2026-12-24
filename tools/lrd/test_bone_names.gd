## Checks that hitboxes.gd and springs.gd find bones Godot renamed on import. Copy all three into a
## Godot project, then:
##   godot --path <project> --headless -s res://test_bone_names.gd
extends SceneTree


func _initialize() -> void:
	var model: Node3D = Node3D.new()
	var skeleton: Skeleton3D = Skeleton3D.new()
	skeleton.add_bone("mixamorig_Hips")
	model.add_child(skeleton)
	var hits: Array = [{"bone": "mixamorig:Hips", "radius": 0.1, "height": 0.4, "offset": [0, 0.2, 0], "axis": [0, 1, 0]}]
	_save("user://hit.json", {"bones": hits})
	_save("user://spring.json", [{"root": "mixamorig:Hips", "end": "mixamorig:Hips"}])
	var base: String = (get_script() as Script).resource_path.get_base_dir()
	var areas: Array = load(base.path_join("hitboxes.gd")).apply(model, "user://hit.json")
	var sim: SpringBoneSimulator3D = load(base.path_join("springs.gd")).apply(model, "user://spring.json")
	var ok: bool = areas.size() == 1 and sim.get_root_bone(0) == 0 and sim.get_end_bone(0) == 0
	print("test_bone_names: ", "ok" if ok else "FAIL areas=%d root=%d end=%d" % [areas.size(), sim.get_root_bone(0), sim.get_end_bone(0)])
	model.free()
	quit(0 if ok else 1)


func _save(path: String, data: Variant) -> void:
	FileAccess.open(path, FileAccess.WRITE).store_string(JSON.stringify(data))
