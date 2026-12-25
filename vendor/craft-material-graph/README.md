# craft-material-graph (vendored)

An unmodified copy of `crates/material-graph` from [craft-libs](https://github.com/storytold/craft-libs) at
`1692910065610368cbbe416056b0fcf86771329f`, MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`).
`sculta-texture` is the only crate that uses it.

- `Cargo.toml` and this file are ours. The original manifest takes its settings from the craft-libs workspace.
- Upstream's `tests/` is left out, because it needs `craft-testkit`. For the same reason `cargo test` does not
  build in this folder. `crates/sculta-texture/tests` covers what Sculta relies on.
- The folder is excluded from the workspace, so Sculta's lints and `rust-version` do not apply to it.

To update: replace `src`, `build`, `build.rs`, `docs`, `clippy.toml` and `NOTICE`, compare the dependencies with
upstream's manifest, and change the revision above. Cooked files may then differ from before.
