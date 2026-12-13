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
