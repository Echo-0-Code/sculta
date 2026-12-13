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
