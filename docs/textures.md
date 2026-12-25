# Textures

## On a part

```python
wall = box(3, 0.2, 2) | mat("brick", texture="brick.tcgraph", tile=1.5)
sign = box(1, 0.05, 1, at=(0, -0.2, 1.4)) | mat("sign", texture="maps/sign", tile=1)
```

```sh
sculta eval --scene --out wall.glb wall.sculta
```

| `mat()` argument | Meaning |
| --- | --- |
| `texture` | A `.tcgraph` recipe (below), a folder with `*basecolor.png`, `*normal.png` and `*orm.png` (any of the three), or one PNG or JPEG for the colour. Paths are found the way `load()` finds them |
| `tile` | Width of one repeat in the scene's unit. Default: 1 m |
| `texture_size` | Width in pixels a recipe is made at. Default: the recipe's own |
| `seed` | Another surface of the same recipe |

- Faces without UVs get them from their position, flat along whichever axis they face, so textures are upright on walls and line up between parts. Faces that have UVs (from `unwrap`, `uv_project` or a loaded model) keep them unless `tile` is given.
- On round sides that projection shows steps where the axis changes. Use `uv_project(project="cylinder")` there.
- The images are multiplied by `color`, `metallic` and `roughness`. With a texture those start at 1, so `color=` tints and nothing is dimmed by default.
- A colour image with an alpha channel is cut out where alpha is under 0.5.
- However many parts use an image, a `.glb` holds it once. `--external-textures`, on `sculta eval` and `sculta-gamedev compile`, saves the images beside the `.glb` instead, so models in one folder that share a texture share its file. Godot imports such files as 2D images at first: open the scene once in the editor, or turn on Mipmaps in their import settings, or they shimmer from afar.
- Images are as large as the recipe says, often 1024 pixels. `texture_size=512` is a quarter of the download.
- `sculta render` shows the plain material colour. To see the images, use [`sculta shot`](shot.md) on the `.glb`; normal and roughness maps need its `photoreal` setting.
- The WebAssembly build and the HTTP server read attached images, but not recipes.

## Recipes from the command line

`sculta-texture` turns a text file into a set of tiling PBR maps. It needs no window, GPU or other program, and the same recipe, size and seed give the same bytes on any number of threads.

```sh
cargo build --release -p sculta-texture

sculta-texture cook examples/textures/brick.tcgraph --out brick
sculta-gamedev compile wall.sculta --out wall.glb --box-uv 2 --texture brick=brick
```

The last command puts the maps on every part with `mat("brick")`, repeating every 2 m. Use one folder per material: `--texture` stops when a folder holds two sets.

| File | Recipe output | Contents |
| --- | --- | --- |
| `<name>_basecolor.png` | `basecolor` (or `albedo`) | sRGB, 8 bit; with alpha only where the recipe has some |
| `<name>_normal.png` | `normal` | 8 bit, +Y up (OpenGL), as glTF and Godot want it |
| `<name>_orm.png` | `ambient_occlusion` (or `ao`), `roughness`, `metallic` | red, green and blue, 8 bit |
| `<name>_height.png` | `height` | grey, 16 bit; not read by `--texture` |

Only the maps a recipe has outputs for are written. If it has some of the three ORM outputs but not all, the others are filled with occlusion 1, roughness 1 or metallic 0, and the command says so.

| Option | Effect |
| --- | --- |
| `--size <n>` | Width in pixels. Default: the recipe's `size` line, or 512 |
| `--seed <n>` | Another surface of the same kind |
| `--set <name>=<value>` | Sets a parameter the recipe exposes, such as `--set rows=12` |
| `--name <name>` | Start of the file names. Default: the recipe's file name |

## Writing a recipe

A recipe is a list of nodes. Each has a number, a kind and settings, and reads other nodes with `@<number>`:

```text
size 1024
node 1 bricks rows=26 cols=8 mortar=0.06 bevel=0.12 offset=0.5 lum_var=0.25 seed=2
node 2 fbm scale=16 octaves=6 seed=7
node 3 blend bg=@1 fg=@2 mode="multiply" opacity=0.35
node 4 normal in=@3 strength=0.6
output height 3
output normal 4
```

Build the height first, then derive colour (`colorize`), normals (`normal`) and occlusion (`ao`) from it, so that all maps agree. [`examples/textures/brick.tcgraph`](../examples/textures/brick.tcgraph) is a complete one.

- `sculta-texture nodes` lists every node with its inputs (optional ones in brackets) and settings. `sculta-texture nodes noise` shows only those that mention "noise".
- A setting that its node does not have is reported as a warning. The evaluator itself ignores it.
- To tile, a pattern has to repeat a whole number of times: use whole numbers for `scale`, `rows`, `cols` and the like, and an even number of `rows` for bricks with `offset=0.5`.
- Radii of blurs and `ao` are in pixels at the recipe's own `size`, and grow with `--size`.
- `expose <name> <node> <setting> <min> <max>` makes a setting available to `--set`.
- Images (`bitmap file="..."`) and linked recipes are found from the recipe's own folder.

The full format, with subgraphs and per-pixel functions, is in [`vendor/craft-material-graph/docs/format.md`](../vendor/craft-material-graph/docs/format.md). The evaluator comes from [craft-libs](https://github.com/storytold/craft-libs), MIT OR Apache-2.0.
