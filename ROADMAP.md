# Sculta Roadmap

A quick look at what works today, what's up next, and where to jump in. See [`CONTRIBUTING.md`](CONTRIBUTING.md) to get started.

This is Lost Rabbit Digital's fork of Sculta (upstream: `wrong-nebula/sculta`). The fork-specific items are in the [LRD fork](#lrd-fork) section below; fork notes are in [`docs/lrd-fork.md`](docs/lrd-fork.md).

## Works Today (`v0.4.6`)

- **Watertight pure-Rust mesh kernel:** booleans (with multi-hole batching), bevels, shell, crease-aware Catmull-Clark `subsurf`, voxel `remesh`, QEM `decimate`, `pipe`, `loft`, `sweep`, `thread`, `text3d`, and linear/radial patterns.
- **`Sculta-Pipe` & strict safety:** semantic selectors, relational placement (`on`, `align`), `clearance()` / `section()` queries, transactional rollback, strict-by-default manifold checks, and GBNF grammar.
- **Zero-GPU visuals & I/O:** ~4 ms 4-view studio PNG renderer, vector SVG blueprints, `.glb`/`.obj`/`.stl` import, and `.glb`/`.step`/`.3mf`/`.stl`/`.obj`/`.svg`/`.blend` export.
- **3D Printing Addon (`sculta-print` Tier 1):** Opt-in workspace crate (`crates/sculta-print`, excluded from `default-members` — `0 bytes` core impact) with 18 printer profiles, 9 materials, 6 heat-set insert specs, 9 pure-Rust DFM checks, 4-view DFM heatmap PNGs, auto-orientation, Deflate AMS/MMU `.3mf` + mm `.step` export, opt-in `--mcp` server, offline research RAG KB (`research/`), and a 222-test E2E suite (`tests/e2e/`).
- **Distribution:** ~1.7–1.8 MB native CLI/MCP (upstream figure; the release binary built from `main` on 2026-12-21 was 7,538,176 bytes, see [`docs/lrd-fork.md`](docs/lrd-fork.md) §5), ~0.8 MB WASM npm package (`sculta-3d`), and opt-in `sculta-server`.

## Up Next

| Track | Focus | Notes / Blueprint | Milestone |
|---|---|---|---|
| **Core & Craftsmanship** | Curved-tool fuzzing, bevel clamping, `--critique` lint, `assert` spatial contracts, `def` macros, cutaway/wire previews | [`contribute/craftsmanship.md`](contribute/craftsmanship.md) | [Milestone #1](https://github.com/wrong-nebula/sculta/milestone/1) |
| **3D Printing (`sculta-print` Tier 2/3)** | Tier 1 shipped (`crates/sculta-print`); next: SLA suction-cup/hollowing, 2D plate nesting, auto-split dovetails, PIP hinges/joints, `@sculta/print` WASM, optional slicer CLI & LAN dispatch | [`contribute/sculta-print.md`](contribute/sculta-print.md) | [Milestone #2](https://github.com/wrong-nebula/sculta/milestone/2) |
| **Unreal Engine (`sculta-ue`)** | Opt-in crate: `UCX_`/`UBX_` collision hulls, lightmap UV2, auto-LODs, pure-Rust `.usda` (OpenUSD) | [`contribute/sculta-ue.md`](contribute/sculta-ue.md) | [Milestone #3](https://github.com/wrong-nebula/sculta/milestone/3) |

*Later / Deferred:* Curvature-aligned quad retopology (`sculta-retopo`) — feasibility note in [`contribute/retopo.md`](contribute/retopo.md).

## LRD fork

Items below come from open work visible in this repository on 2026-12-21. Evidence is given for each.

1. **Sync with upstream.** `upstream/main` has 6 commits that `origin/main` lacks: `c259a99`, `4e5e8f2`, `0458c43`, `72f85d5`, `f50ff23`, `bdf8553` (`git log origin/main..upstream/main`). They add the 0.4.7 release workflow and install scripts (`.github/workflows/release-macos-windows.yml`, `scripts/install.sh`, `scripts/install.ps1`) and switch upstream's contribution policy to issues only. Follow [`docs/lrd-fork.md`](docs/lrd-fork.md) §4. Rebuild `wasm/sculta.wasm` after the merge.
2. **Make three test targets pass without workarounds.** Observed on 2026-12-21: `sculta-core --test fuzz_invariants` aborts with `STATUS_STACK_BUFFER_OVERRUN` on Windows debug builds (also on unpatched HEAD); `sculta-lang --test lang_expressiveness` overflows the stack in `test_parametric_def_macros` (`crates/sculta-lang/tests/lang_expressiveness.rs:124`) unless `RUST_MIN_STACK=67108864` is set; `sculta-core --test decimate_borders` fails in `borders_hold_their_line` (`crates/sculta-core/tests/decimate_borders.rs:57`) on `origin/main`. That test file exists only on `origin/main`, not on `upstream/main`. All three were fixed on 2026-12-24.
3. **Triage remote branches not merged into `origin/main`.** `git branch -r --no-merged origin/main` lists 20 `origin/*` and 14 `upstream/*` branches (counted 2026-12-21: 34 lines, no `HEAD` pointer lines). Examples: `origin/fix/audit-hardening` (last commit 2026-12-04), `origin/feat/error-fix-hints` (2026-12-09), `origin/tear_bug_hunting_models` (2026-12-11), `origin/feat/checked-step-export` (2026-12-10). Each one needs a merge, rebase, or delete decision.
4. **Decide on contribution licensing.** `origin/chore/contribution-licensing` (commit `3444efa`, 2026-12-09) adds "contribution licensing terms and DCO check" and is not merged into `origin/main`. A branch with the same name exists on `upstream` (`upstream/chore/contribution-licensing`).
5. **Resolve `sculta-print` blueprint gaps.** In `crates/sculta-print/src`, nothing matches `--verify-roundtrip`, `manifest.json`, or a `plate_1.json` writer (`export_3mf.rs` writes `plate_1.png` only); `gate.rs` does not exist. `contribute/sculta-print.md` lists these as planned. Either implement them or mark them as planned in the blueprint.
6. **Wire or drop the self-intersection check in `sculta-print`.** `contribute/sculta-print.md` says the DFM audit reuses `sculta_core::boolean::check_self_intersections`. `crates/sculta-print/src` has no reference to it. The function exists at `crates/sculta-core/src/boolean.rs:6972`.
7. **Make `sculta print` dispatch real or remove the claim.** `sculta print --help` on the 2026-12-21 release binary returns `unknown subcommand 'print'`. `bin/sculta.mjs` contains no forwarding to `sculta-<subcmd>` binaries.
8. **Re-measure the distribution size.** The release binary built from `main` on 2026-12-21 is 7,538,176 bytes. The "~1.7–1.8 MB" figure appears in `ROADMAP.md`, `CONTRIBUTING.md`, and `AGENTS.md`. Measure with the release profile and update every mention.

## Separate Companion Apps (Out of Core Scope)

To keep Sculta's modeling kernel fast and tiny, these are planned as separate companion apps/addons that consume Sculta's `.glb` output rather than living in core:

- **Headless PBR renderer.** In this fork: `sculta shot` rasterises by default and path traces with `"style": "photoreal"` (`crates/sculta-cine`, see [`docs/shot.md`](docs/shot.md#photoreal-style)); the modeling kernel is untouched.
- **Animation retargeting.** In this fork: `retarget(...)` moves a clip between humanoid skeletons (`crates/sculta-core/src/retarget.rs`), beside rigging, skinning and shape keys (`rig.rs`, `rig_export.rs`, `rig_morph.rs`). Game map baking exists in `crates/sculta-gamedev` (`src/bake.rs`, `src/light.rs`). See [`CONTRIBUTING.md`](CONTRIBUTING.md), rule 4.
