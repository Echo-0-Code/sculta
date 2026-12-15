# `sculta shot`: animated shots in one process

`sculta shot` loads the models once and renders every frame of a camera track,
in parallel on all cores. It is for cinematics and turntables: where
`sculta render --camera` draws one studio preview, a shot file describes cuts,
moving cameras and keyed part transforms.

```bash
sculta shot intro.json -o frames/f_%04d.png            # every frame in the shot
sculta shot intro.json -o stills/s_%04d.png --frames 75,250,450,650
```

Output paths take `%04d` or `####` for the frame number.

## Shot file

Coordinates are Sculta's right-handed Z-up. Keys are `[[frame, [x, y, z]], ...]`,
interpolate linearly and hold outside their range; any vector may be a constant instead.

```json
{
  "width": 1280, "height": 720, "fps": 30, "frames": [1, 720],
  "root": "models",
  "background": [0.01, 0.012, 0.02],
  "models": [{"glb": "ship.glb", "group": "ship"}, {"glb": "field.glb"}],
  "groups": {
    "ship": {"loc": [[1, [-130, 4, -2]], [720, [150, 10, 5]]], "rot": [[1, [-6, 0, 0]], [720, [0, 0, 0]]]}
  },
  "cameras": [
    {"start": 1,   "lens": 30, "eye": [[1, [-10, -55, 10]], [150, [5, -48, 7]]], "target": [40, 0, 0]},
    {"start": 150, "lens": 28, "eye": [-5, -22, -3], "target_group": "ship"},
    {"start": 360, "lens": 35, "parent": "ship", "eye": [-30, -7, 4], "target": [60, 0, 5]}
  ],
  "cull": [{"prefix": "rock", "radius": 11, "segments": [[[-10, -55, 10], [40, 0, 0]]]}]
}
```

| Field | Meaning |
|---|---|
| `models[].glb` | A `.glb` (for example from `sculta eval --scene --out`); each named node is a part, with its materials and UVs. Paths are relative to `root`, itself relative to the shot file. |
| `models[].group` | The parts follow this group's transform. |
| `groups.NAME` | `loc`, `rot` (XYZ Euler degrees, Blender's default order) and an optional `parent` group. |
| `cameras[]` | A cut holds from `start` until the next cut. `lens` is mm on a 36 mm sensor fitted to the longer image side (Blender's Auto fit); `fov_y` (degrees) is the alternative. `target` or `target_group`; `parent` puts `eye` and `target` in a group's space; `up` defaults to `+Z`; `clip` to `[0.1, 2000]`. |
| `cull[]` | Drops parts whose name starts with `prefix` and whose bounds centre is within `radius` of a segment, to keep lines of sight clear. |
| `background` | Display sRGB colour behind everything. |
