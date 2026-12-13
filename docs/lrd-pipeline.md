# Lost Rabbit Digital pipeline

First-pass models are made in Sculta, then exported for Godot 4.7.

| Step | Tool |
| --- | --- |
| Model, UVs, LODs, colliders, sockets | `sculta`, `sculta-gamedev compile` |
| Tiling PBR materials | `tools/lrd/material_maps.py` (MaterialCraft), then `--texture <material>=<folder>` |
| Baked lighting and AO atlas per room | `blender -b --python tools/lrd/bake_room.py -- in.glb out.glb` |
| Procedural animal skeletons and spring bones | `lrd_animal_actions` (`animal_skeleton.gd`) |
| Humanoid skeleton and spring bones | `lrd_npc_actions` (`humanoid_skeleton.gd`) |

## Still done in Blender

- Rigging and skinning of characters modelled in Sculta, and hand-made animation.
- Sculpting, Geometry Nodes, shader work and final renders.
- Retopology and hand-placed UVs for hero assets.

## Rigging a Sculta model

Sculta has no skeletons, so rigging is a Blender headless step over its `.glb` (Blender 5.0):

```sh
sculta eval --scene --out model.glb model.sculta          # one named node per part
blender -b --python tools/lrd/rig_model.py -- model.glb rig.json model_rigged.glb
```

- Author each movable thing as its own part (`forearm_l`, not one welded body). Every part must appear
  in `bind`; the script stops and lists any that do not.
- `rig.json` uses the same Z-up numbers as the `.sculta` file. See the docstring of
  `tools/lrd/rig_model.py` for the format.
- A part bound to one bone is rigid. A part bound to a list of bones bends along them (tails, aerials,
  torsos).
- For humanoids use the `SkeletonProfileHumanoid` bone names so Godot can retarget clips onto them.
- Animations become glTF clips. Spring bones cannot be stored in glTF, so they are written to
  `model_rigged.glb.springs.json`; copy `tools/lrd/springs.gd` into the game and call
  `apply(instance, path)`.

## Lessons from generating game parts in bulk (walkers)

`examples/lrd/build_walkers.py` writes nine `.sculta` files from Python helpers and builds them. What it taught:

- **Axes.** Sculta is Z-up, glTF and Godot are Y-up: a Sculta point `(x, y, z)` arrives in Godot as `(x, z, -y)`.
  Game "down" is Sculta `-z`; the game Z axis is Sculta `-y`. Write a `gp(x, y, z)` helper and author in game coordinates.
- **Rotation pivots.** `box(...) | rot(a,b,c) | move(...)` rotates about the part's own centre, then places it.
  `box(..., at=(...)) | rot(...)` rotates about the origin, which throws the part away from where `at` put it.
  For anything tilted, build at the origin, `rot`, then `move`.
- **Which `rot` is which.** `rot(0,t,0)` tilts in the game XY plane; `rot(t,0,0)` tilts in the game YZ plane;
  `rot(0,0,t)` spins about the vertical, which is almost never what a lean wanted.
- **Check for floating parts.** Render a front and a side view of every generated part and look for pieces that touch
  nothing. Most mistakes were a pole not reaching its sign or a barrel on the wrong rotation axis.
- Prefer built-in `cyl(axis=)`, `cone`, `array` and `mirror` over hand-placed rotated boxes where they fit.
- **Floating pieces.** `eval` now warns when one part has groups of shells with real gaps between them
  (`part 'x' has N groups of shells with gaps...`). It uses bounding boxes, so it never flags pieces that merely sit
  close. Scattered-prop parts (spikes, banners) trigger it on purpose; for a single object it means a piece misses its mount.
- **Game units.** Games read glTF as metres. `sculta-gamedev compile --height 1.8` fits a model's Z height, or
  `--scale 0.1` multiplies it; sockets scale with the model. The MCP `compile` tool takes `scale` and `height` too.
