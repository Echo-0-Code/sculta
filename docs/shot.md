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
Numbers that can be keyed (`scale`, `alpha`, `energy`, `exposure`) take `[[frame, value], ...]` the same way.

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
| `groups.NAME.scale` | Uniform scale about the group's origin (its pivot), constant or keyed; `0` draws nothing. Grows a model in place: `{"scale": [[1, 0], [60, 1]]}`. Children inherit it. |
| `groups.NAME.visible` | `true`/`false`, or steps `[[frame, bool], ...]`, each holding until the next. A hidden group draws nothing and casts no shadow. Children inherit it. |
| `groups.NAME.alpha` | Opacity multiplied into every material of the group, constant or keyed, for cross-fades. Below 1 the group draws in the blended pass; below 0.5 it stops casting shadows. Children multiply it in. |
| `cameras[]` | A cut holds from `start` until the next cut. `lens` is mm on a 36 mm sensor fitted to the longer image side (Blender's Auto fit); `fov_y` (degrees) is the alternative. `target` or `target_group`; `parent` puts `eye` and `target` in a group's space; `up` defaults to `+Z`; `clip` to `[0.1, 2000]`. |
| `cull[]` | Drops parts whose name starts with `prefix` and whose bounds centre is within `radius` of a segment, to keep lines of sight clear. |
| `background` | Display sRGB colour behind everything. |

## Lights and world (step 2)

```json
"world": {"color": [0, 0, 0],
          "nebula": [{"scale": 1.4, "octaves": 8, "color": [0.02, 0.11, 0.14], "ramp": [0.42, 0.75]}],
          "stars": {"count": 60000, "brightness": 3.0, "seed": 7}},
"lights": [{"type": "sun", "rot": [50, 10, 140], "color": [1.0, 0.82, 0.62], "energy": 9}],
"shadows": {"size": 2048, "distance": 120}
```

| Field | Meaning |
|---|---|
| `world.color` / `world.image` | sRGB colour, or an equirectangular PNG (Z up), times `strength`. Baked once into a cube map. A keyed `color` tints the baked sky each frame by its ratio to the first frame's colour (and the default ambient with it), so a sky can run from dawn to dusk. |
| `world.nebula[]` | Fractal-noise clouds added over it: linear `color` faded in across `ramp`. |
| `world.stars` | `count` point stars, splatted sub-pixel each frame so they do not flicker. |
| `world.ambient` | Linear ambient light, constant or keyed; defaults to the world's average colour. |
| `lights[]` | `sun` (`rot` as Blender XYZ Euler degrees shining down local -Z, or `dir`; `energy` is irradiance like Blender's Strength) or `point` (`pos`, optional `group`; `energy` in W). Suns cast PCF shadow-mapped shadows unless `"shadow": false`. `rot`, `dir`, `color` and `energy` may all be keyed (a moving sun, a reddening dusk). |
| `shadows` | Map resolution per sun, and how far from the camera shadows reach. |

Surfaces use Lambert diffuse plus GGX specular from each material's colour, metallic and roughness.

## Textures and procedural surfaces (step 3)

```json
"models": [{"glb": "ship.glb", "group": "ship",
            "textures": {"dir": "tex", "skip": ["thruster", "navlight", "glass"]}}],
"materials": {"rock": {"procedural": {"scale": 3, "detail_scale": 14, "bump": 0.8, "displace": 0.35,
                                      "colors": [[0.05, 0.045, 0.04], [0.28, 0.23, 0.19]]}}}
```

| Field | Meaning |
|---|---|
| `models[].textures` | PBR maps for the model's materials: `dir/pattern` with `{mat}` and `{channel}` (default `mesh_{mat}_{channel}.png`, TextureCraft's export names). `baseColor` (sRGB), `roughness`, `metallic` and `normal` (tangent space, +Y up) are read; `ambientOcclusion` too with `"ao": true`. Sampled through the faces' UVs (`unwrap()`), with mip maps picked by distance. |
| `materials.NAME` | Overrides `color`, `roughness`, `metallic` for every material of that name. `color` may be keyed (leaves from green to autumn). |
| `materials.NAME.procedural` | Two-tone fractal-noise `colors` and a noise `bump`, over the part's bounds scaled to 0..1 (`"space": "object"`, like Blender's Generated coordinates) or per metre (`"world"`). `displace` subdivides the part twice and pushes it out by noise up to that many metres, with smooth normals. `"pattern": "bands"` swaps the noise colours for stripes along `axis` (`x`/`y`/`z`), bent by `distortion`, matching Blender's Wave texture in Bands mode (same `scale` and Distortion in object space), e.g. a gas giant: `{"pattern": "bands", "scale": 1.6, "distortion": 9, "bump": 0, "colors": [[0.3,0.16,0.08],[0.75,0.55,0.36]]}`. |

## Bloom and view transform (step 4)

```json
"post": {"view": "agx", "look": "punchy", "exposure": 0, "bloom": {"strength": 0.6, "threshold": 1.0}}
```

Shading runs in linear HDR. `bloom` adds glow around values above `threshold` from a blurred half-resolution
pyramid (`levels`, `tint`). `view` is `standard` (clip) or `agx` (Blender's default view transform, optional
`punchy` look); `exposure` is in stops, constant or keyed. Emissive materials (`emissive_strength` above 1) bloom.

## Anti-aliasing, motion blur and translucency (step 5)

```json
"samples": 8, "shutter": 0.35,
"materials": {"plume": {"emissive": [3.0, 1.65, 0.66],
                        "fade": {"axis": "x", "from": [1.0, 0.85], "to": [0.3, 0.0]}}}
```

| Field | Meaning |
|---|---|
| `samples` | Sub-frames per frame, each shifted by a Halton sub-pixel offset (anti-aliasing) and averaged in HDR before bloom and tone mapping. |
| `shutter` | Spreads the samples over this many frames around each frame (Blender's motion blur Shutter). Shadow maps are built once per frame. |
| `materials.NAME.alpha` / `fade` | Translucent materials (`alpha < 1`, or a `fade` ramp of alpha along one axis of each part's bounds, 0..1) draw after the opaque scene, sorted back to front and blended over it, both faces. `emissive` (linear) and `emissive_strength` override the glow. |

## Contact shadows, fog and depth of field (step 6)

```json
"ao": {"radius": 0.7, "strength": 1.0, "samples": 10},
"fog": {"color": [0.36, 0.43, 0.56], "density": 0.002, "falloff": 32, "start": 8, "glow": 0.0025},
"cameras": [{"start": 1, "lens": 40, "eye": [0, -4, 2], "target": [0, 0, 2], "focus": [[1, 3.0], [60, 2.0]], "aperture": 0.035}]
```

| Field | Meaning |
|---|---|
| `ao` | Screen-space ambient occlusion from the depth buffer: surfaces within `radius` metres of each other shade each other. `strength` scales it, `samples` is per pixel and sub-frame (default 8), and `direct` (0.3) is the share that also darkens direct light. Ambient light gets all of it. |
| `fog.color` / `density` | Display sRGB colour and extinction per metre, both keyable. |
| `fog.falloff` / `base` | Height fog: `density` holds at z = `base` and falls by e every `falloff` metres up. `falloff` 0 (default) is the same at every height. |
| `fog.start` | Metres of clear air in front of the camera. |
| `fog.sky_distance` | How far away the background counts as being (1000). Upward rays leave height fog and stay clear; the horizon fills in. |
| `fog.glow` | Scattering per metre around point lights, keyable: halos round lamps in thick air. Not shadowed; surfaces in front still cut it off. |
| `cameras[].focus` / `aperture` | Distance in focus and the lens opening's diameter, in metres, both keyable. Blur is capped at 2.5 % of the image height. |

`ao` and focus are screen-space: translucent materials cast no occlusion and are blurred with what is behind them.
