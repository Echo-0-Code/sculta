# Tiling textures from text recipes

`sculta-texture` turns a text file into a set of tiling PBR maps. It needs no window, GPU or other program, and the same recipe, size and seed give the same bytes on any number of threads.

```sh
cargo build --release -p sculta-texture

sculta-texture cook examples/textures/brick.tcgraph --out brick
sculta-gamedev compile wall.sculta --out wall.glb --box-uv 2 --texture brick=brick
```

The second command puts the maps on every part with `mat("brick")`, repeating every 2 m. Use one folder per material: `--texture` stops when a folder holds two sets.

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
