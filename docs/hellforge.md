# HellForge export

`sculta-hellforge` writes a script's model onto the joints of a skeleton file. The joints keep their exact place, turn and scale, and each moving part is a rigid mesh under its joint.

Use it when the joints already exist and animations rely on them. `sculta eval --rigged` builds its own joints from `bone(...)` instead, and writes a skinned mesh.

```bash
cargo build --release -p sculta-hellforge

# A bone(...) line per joint, to start the script from
sculta-hellforge joints skeleton.gltf > gun.sculta

sculta-hellforge export gun.sculta --skeleton skeleton.gltf --out gun.glb --body boss
```

`export` prints a JSON report: joints, added joints, moved joints, and the triangles per mesh.

## The script

```
units("m")
hull = box(0.05, 0.4, 0.1, at=(0, 0, 0.05))
knob = cyl(0.01, 0.06, axis="y") | move(0.028, 0.06, 0.08)
bone("boss", "", (0, 0, 0.05), (0, 0, 0.07))
bone("bolt", "boss", (0.028, 0.06, 0.08), (0.028, 0.06, 0.1))
bind("hull", "boss")
bind("knob", "bolt")
```

- Model every part where it sits in the finished model. The export moves it into the space of its joint.
- Only joints that a part is bound to need a `bone(...)` line. All others come from the skeleton file.
- Every part must be bound to exactly one bone. An unbound part or a part that bends over several bones is an error.
- If a bone or marker has the name of a joint but another place, the joint wins. A difference over 0.1 mm is listed under `moved`.
- A bone or marker that the skeleton lacks becomes a new joint under its parent, on the model's axes. The report lists it under `added_joints`.
- Animation clips are not written. The report counts them.

## The skeleton file

| | `.gltf` | `.glb` |
|---|---|---|
| Meant for | joints exported from the game | a finished model |
| Starts at | the node named `root`; the helper nodes above it are left out | every top node |
| Axes | Z-up | Y-up |

`--root` and `--axes` change this. Nodes that only carry a mesh are left out. A joint written as a `matrix` is an error, and so is a scale of 0.

To give a joint another transform, for example a scale of 0.001 to hide what the game attaches there, change it in the skeleton file.

## The model file

- One node per joint, and under it at most one mesh node: `mesh_<joint>`, or `body` for the joint given with `--body`.
- One material, `m_weapon` unless `--material` says otherwise, and no images.
- UV set 0 is one atlas over all parts, with 4 pixels between islands. See below.
- UV set 1 is the same layout, scaled per island to 1 unit per metre for tiling detail.
- UV set 2 is (2, 2) everywhere. The weapon material draws decals inside 0..1 only.
- Two nodes with the same name are an error, also when they differ only by an ending like `.001`.

## The atlas

- The islands come from the packer that `sculta-gamedev compile --uv0-mode atlas` uses. An island never crosses from one material to another.
- Equal pieces share one patch, so repeated screws or ribs cost the space of one. A piece is a connected group of faces. It may be moved, turned or mirrored, and it may be in another part or on another joint.
- Pieces with different materials never share. Give a piece a material of its own if it needs its own patch, for example for lettering.
- Shared pieces show the same baked shadow and wear.
- `--atlas-size` takes a power of two from 64 to 8192.
- `atlas` in the report has the share of the texture in use (`fill`), the number of islands, the pieces on a shared patch (`shared_copies`) and `pixels_per_metre`.

## Tests

`cargo test -p sculta-hellforge`. They use a made-up skeleton. Do not add game files or models from mods to this repository.
