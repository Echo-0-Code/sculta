# TextureCraft crates (vendored)

Copies of `crates/bake`, `crates/compose`, `crates/core`, `crates/geom` and `crates/texel` from
[texturecraft](https://github.com/storytold/texturecraft) at `b7ce09a0476635466e057dc75b9cc1540ddce437`,
MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`). `sculta-gamedev bake-maps` and
`layer()` in scripts use them.

- One change of ours in `crates/geom`: ray casts walk the BVH folded four wide (`bvh/wide.rs`, `Bvh::wide`,
  `Bvh::traverse`), about 1.6 times faster map baking. Same hits; where two triangles share an edge the other one
  of the two may be named. Carry it over when updating.
- `Cargo.toml` and this file are ours. The original workspace manifest names every TextureCraft crate.
- `NOTICE` is upstream's whole file; most of what it lists belongs to parts that are not copied here.
- The folder is excluded from Sculta's workspace, so Sculta's lints and `rust-version` do not apply to it.

To update: replace the five folders, `NOTICE` and the licences, compare the dependency versions with upstream's
workspace manifest, and change the revision above. Baked files may then differ from before.
