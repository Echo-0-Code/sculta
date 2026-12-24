## Adds the bone hitboxes written by `sculta eval --rigged` (<model>.glb.hitboxes.json).
##   var model := load("res://x.glb").instantiate()
##   preload("res://hitboxes.gd").apply(model, "res://x.glb.hitboxes.json")
## Each bone gets a BoneAttachment3D > Area3D "Hitbox_<bone>" > CapsuleShape3D that follows
## the animation. Returns the Area3Ds (meta "bone" = bone name) so a game can set layers.
## body_shape() gives the upright CapsuleShape3D + offset for a CharacterBody3D.
static func apply(model: Node, json_path: String, layer: int = 1, mask: int = 0) -> Array[Area3D]:
	var out: Array[Area3D] = []
	var data = JSON.parse_string(FileAccess.get_file_as_string(json_path))
	var found := model.find_children("*", "Skeleton3D", true, false)
	if found.is_empty() or not data is Dictionary:
		return out
	var skeleton := found[0] as Skeleton3D
	for h in data.get("bones", []):
		var idx := _bone(skeleton, h.bone)
		if idx < 0:
			continue
		var bone := skeleton.get_bone_name(idx)
		var att := BoneAttachment3D.new()
		att.name = "HitboxBone_" + bone
		skeleton.add_child(att)
		att.bone_name = bone
		var area := Area3D.new()
		area.name = "Hitbox_" + bone
		area.collision_layer = layer
		area.collision_mask = mask
		area.monitoring = mask != 0
		area.set_meta("bone", bone)
		att.add_child(area)
		var cs := CollisionShape3D.new()
		var cap := CapsuleShape3D.new()
		cap.radius = h.radius
		cap.height = h.height
		cs.shape = cap
		cs.transform = _capsule_xform(_v(h.offset), _v(h.axis))
		# The attachment follows the posed bone; undo the bone's rest rotation (none from
		# Sculta, but a re-imported rig may have one) so offset/axis stay in model space.
		var rest := skeleton.get_bone_global_rest(idx)
		cs.transform = Transform3D(rest.basis.inverse(), Vector3.ZERO) * cs.transform
		area.add_child(cs)
		out.append(area)
	return out

## Godot's glTF import writes ":" and "/" in bone names as "_" (mixamorig:Hips).
static func _bone(skeleton: Skeleton3D, bone: String) -> int:
	var idx := skeleton.find_bone(bone)
	return idx if idx >= 0 else skeleton.find_bone(bone.replace(":", "_").replace("/", "_"))

## The upright body capsule: {"shape": CapsuleShape3D, "position": Vector3}.
static func body_shape(json_path: String) -> Dictionary:
	var data = JSON.parse_string(FileAccess.get_file_as_string(json_path))
	if not data is Dictionary or data.get("body") == null:
		return {}
	var b: Dictionary = data.body
	var cap := CapsuleShape3D.new()
	cap.radius = b.radius
	cap.height = b.height
	return {"shape": cap, "position": _v(b.centre)}

static func _v(a) -> Vector3:
	return Vector3(a[0], a[1], a[2])

## Capsules run along local Y; turn Y onto `axis`.
static func _capsule_xform(offset: Vector3, axis: Vector3) -> Transform3D:
	var y := axis.normalized()
	var helper := Vector3.FORWARD if absf(y.dot(Vector3.FORWARD)) < 0.9 else Vector3.RIGHT
	var x := helper.cross(y).normalized()
	var z := x.cross(y).normalized()
	return Transform3D(Basis(x, y, z), offset)
