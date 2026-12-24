## Bakes a scene that is posed at runtime (GDScript walk cycles, IK, procedural creatures) into an
## animated .glb that `sculta shot` plays with `models[].clip`. Run it from the game's project:
##   godot --path <game> --headless --fixed-fps 30 -s res://<path>/bake_clip.gd -- \
##       --scene res://crew.tscn --fps 30 --frames 480 --out /abs/crew_walk.glb [--clip Walk] [--warmup 0]
## `--fixed-fps` (an engine flag) makes every frame advance 1/fps, so scripts that use delta run at
## film speed; give the same rate to the script as `--fps`.
## It plays the scene for `--warmup` frames, then records `--frames` frames: every bone's final pose
## (after SkeletonModifier3D nodes such as IK, read in `skeleton_updated`) and every Node3D's local
## transform. Tracks that never move are dropped. The clip is saved at `--fps`, so the shot's `fps`
## should match; set `models[].clip.start` to the shot frame the recording begins on.
extends SceneTree

var _root: Node3D
var _fps: float = 30.0
var _frames: int = 0
var _warmup: int = 0
var _frame: int = -1
var _out: String = ""
var _clip: String = "Baked"
## Per bone ("skeleton path:bone name") or node path: one [position, rotation, scale] per frame.
var _samples: Dictionary[String, Array] = {}
var _skeletons: Array[Skeleton3D] = []
var _nodes: Array[Node3D] = []
var _latest: Dictionary[Skeleton3D, Array] = {}


func _initialize() -> void:
	var args: Dictionary[String, String] = _parse(OS.get_cmdline_user_args())
	_fps = args.get("fps", "30").to_float()
	_frames = args.get("frames", "0").to_int()
	_warmup = args.get("warmup", "0").to_int()
	_out = args.get("out", "")
	_clip = args.get("clip", _clip)
	if not args.has("scene") or _frames < 2 or _out.is_empty() or _fps <= 0.0:
		_fail("needs --scene res://x.tscn, --frames N (2 or more) and --out file.glb")
		return
	var packed: PackedScene = load(args["scene"]) as PackedScene
	if packed == null:
		_fail("cannot load " + args["scene"])
		return
	var inst: Node = packed.instantiate()
	if not inst is Node3D:
		_fail("the scene's root must be a Node3D")
		return
	_root = inst as Node3D
	root.add_child(_root)
	process_frame.connect(_on_frame)


## Finds the nodes to record, again each frame: scenes build parts in `_ready` or later.
## The root itself is a candidate too: its transform is recorded under the track path ".".
func _scan() -> void:
	var found: Array[Node] = [_root]
	found.append_array(_root.find_children("*", "Node3D", true, false))
	for n: Node in found:
		if n is Skeleton3D:
			var sk: Skeleton3D = n as Skeleton3D
			if not _skeletons.has(sk):
				_skeletons.append(sk)
				sk.skeleton_updated.connect(_on_skeleton_updated.bind(sk))
		elif not n is BoneAttachment3D and not _nodes.has(n):
			_nodes.append(n as Node3D)


func _parse(user_args: PackedStringArray) -> Dictionary[String, String]:
	var out: Dictionary[String, String] = {}
	var i: int = 0
	while i < user_args.size():
		var a: String = user_args[i]
		if a.begins_with("--") and i + 1 < user_args.size():
			out[a.trim_prefix("--")] = user_args[i + 1]
			i += 2
		else:
			i += 1
	return out


func _fail(msg: String) -> void:
	push_error("bake_clip: " + msg)
	quit(1)


## Frame `_frame - 1` has finished (scripts ran, skeletons updated) when frame `_frame` starts.
func _recording() -> bool:
	var done: int = _frame - 1
	return done >= _warmup and done < _warmup + _frames


## Keep each skeleton's latest final pose, after every modifier (IK and such) ran: Godot puts the
## unmodified pose back once the skin is drawn, so it can only be read here.
func _on_skeleton_updated(sk: Skeleton3D) -> void:
	var poses: Array = []
	for b: int in sk.get_bone_count():
		poses.append([sk.get_bone_pose_position(b), sk.get_bone_pose_rotation(b), sk.get_bone_pose_scale(b)])
	_latest[sk] = poses


func _on_frame() -> void:
	_frame += 1
	if _recording():
		_scan()
		for n: Node3D in _nodes:
			if is_instance_valid(n):
				_push(str(_root.get_path_to(n)), [n.position, n.quaternion, n.scale])
		for sk: Skeleton3D in _skeletons:
			if not _latest.has(sk):
				_on_skeleton_updated(sk)
			var poses: Array = _latest[sk]
			var base: String = str(_root.get_path_to(sk)) + ":"
			for b: int in poses.size():
				_push(base + sk.get_bone_name(b), poses[b])
	elif _frame - 1 >= _warmup + _frames:
		process_frame.disconnect(_on_frame)
		_write()


func _push(key: String, trs: Array) -> void:
	if not _samples.has(key):
		_samples[key] = []
	var list: Array = _samples[key]
	# Fill a track that began late (a node added mid-recording) from its first sample.
	while list.size() < _frame - 1 - _warmup:
		list.append(trs)
	list.append(trs)


func _moves(list: Array, k: int) -> bool:
	for s: Array in list:
		if k == 1:
			if not (s[1] as Quaternion).is_equal_approx(list[0][1] as Quaternion):
				return true
		elif not (s[k] as Vector3).is_equal_approx(list[0][k] as Vector3):
			return true
	return false


func _write() -> void:
	# Freeze the scene so scripts do not move it while it is written.
	_root.process_mode = Node.PROCESS_MODE_DISABLED
	var anim: Animation = Animation.new()
	anim.length = float(_frames - 1) / _fps
	var types: Array[int] = [Animation.TYPE_POSITION_3D, Animation.TYPE_ROTATION_3D, Animation.TYPE_SCALE_3D]
	var tracks: int = 0
	for key: String in _samples:
		var list: Array = _samples[key]
		for k: int in 3:
			if not _moves(list, k):
				continue
			var t: int = anim.add_track(types[k])
			anim.track_set_path(t, NodePath(key))
			anim.track_set_interpolation_type(t, Animation.INTERPOLATION_LINEAR)
			for f: int in list.size():
				var time: float = float(f) / _fps
				match k:
					0: anim.position_track_insert_key(t, time, list[f][0] as Vector3)
					1: anim.rotation_track_insert_key(t, time, list[f][1] as Quaternion)
					_: anim.scale_track_insert_key(t, time, list[f][2] as Vector3)
			tracks += 1
	# Put the scene back in its first recorded pose, so the .glb's rest matches frame 0.
	for key: String in _samples:
		var first: Array = _samples[key][0]
		var parts: PackedStringArray = key.split(":")
		var node: Node = _root.get_node_or_null(NodePath(parts[0]))
		if parts.size() > 1 and node is Skeleton3D:
			var sk: Skeleton3D = node as Skeleton3D
			var b: int = sk.find_bone(parts[1])
			sk.set_bone_pose_position(b, first[0] as Vector3)
			sk.set_bone_pose_rotation(b, first[1] as Quaternion)
			sk.set_bone_pose_scale(b, first[2] as Vector3)
		elif node is Node3D:
			# Scale before rotation, as Node3D composes it: `scaled` would scale the rotated axes and shear.
			(node as Node3D).transform = Transform3D(Basis(first[1] as Quaternion) * Basis.from_scale(first[2] as Vector3), first[0] as Vector3)
	var player: AnimationPlayer = AnimationPlayer.new()
	player.name = "BakedClip"
	var lib: AnimationLibrary = AnimationLibrary.new()
	lib.add_animation(_clip, anim)
	player.add_animation_library("", lib)
	_root.add_child(player)
	# The exporter walks owned nodes: own everything, including nodes made at runtime.
	for n: Node in _root.find_children("*", "", true, false):
		n.owner = _root
	var doc: GLTFDocument = GLTFDocument.new()
	var state: GLTFState = GLTFState.new()
	var err: Error = doc.append_from_scene(_root, state)
	if err == OK:
		err = doc.write_to_filesystem(state, _out)
	if err != OK:
		_fail("export failed: " + error_string(err))
		return
	print("bake_clip: %d frames at %s fps, %d tracks, clip `%s` -> %s" % [_frames, _fps, tracks, _clip, _out])
	quit(0)
