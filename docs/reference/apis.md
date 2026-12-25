# MCP, JS/TS/Edge, and HTTP API reference

Exact interface contracts verified against `wrong-nebula/sculta` `v0.4.6` (`crates/sculta-mcp/src/main.rs`, `bin/sculta-mcp.mjs`, `lib/edge.mjs`, `lib/workerd.mjs`, `lib/index.mjs`, `lib/index.d.ts`, and `crates/sculta-server/src/main.rs`).

## MCP stdio JSON-RPC 2.0 API

- **Executables**: native `sculta-mcp` (`crates/sculta-mcp`) or npm WASM `sculta-mcp` / `sculta-3d-mcp` / `sculta mcp` (`bin/sculta-mcp.mjs`, `package.json` `bin`). Native `sculta` has no `mcp` subcommand: `sculta mcp` exits `2`.
- **Transport**: newline-delimited JSON-RPC 2.0 over stdin/stdout.
- **Frame limit** (native server): a single request line larger than 16 MiB is rejected with JSON-RPC error `-32600`; the rest of the line is drained and the session stays usable.
- **Protocol version**: `"2024-11-05"`.
- **Server identity**: `{ "name": "sculta-mcp", "version": "0.4.6" }`.
- **Supported methods**: `initialize`, `ping`, `tools/list`, `tools/call`.
- **Token budget**: The contributor ceiling is fewer than 800 `o200k` tokens across all four tool definitions.
- **File-access roots (opt-in)**: start either server with `--root DIR` (repeatable) or `SCULTA_MCP_ROOT=DIR[:DIR]` to confine `eval.out`, `export.path`/`paths`, and `load()`/`import()` files to those folders. Symlinks (including dangling links) and `..` are resolved before the check, and a path with `..` after a folder that does not exist yet is refused; a request with any path outside the roots is refused whole, before anything is written. Without a root the servers keep their unrestricted behaviour. The native `sculta-mcp`, `sculta-print --mcp` and `sculta-cad --mcp` exit 2 when a root is blank, a `--root` has no folder, or a root is not an existing folder. Recommended whenever an agent can be steered by untrusted content.
- **Relative paths** in native and npm `sculta-mcp` resolve from the launch folder if it is inside any configured root. When launched outside all configured roots, the server uses the first root for exports and imports. For example, `out: ["b.glb"]` writes `<first-root>/b.glb`.
- **Session journals** set via `--log` or `SCULTA_MCP_LOG` keep relative paths anchored to the launch folder. If a write fails, the server warns once on stderr and keeps trying to log later calls.
- **Same roots for `sculta-print --mcp` and `sculta-cad --mcp`**: both accept the same `--root DIR` / `SCULTA_MCP_ROOT` and apply it to every file a tool reads or writes: `input` files, `out` and `heatmap_out`, and `load()`/`import()` inside scripts. Any argument after `--mcp` other than `--root` is a usage error (exit 2), so a typo cannot start an unrestricted server.

### MCP tools

| Tool | Arguments | Defaults / behavior |
| --- | --- | --- |
| `eval` | `{ code: string, strict?: boolean, out?: string \| string[], part?: string, scene?: boolean, size?: integer, view?: "quad" \| "front" \| "back" \| "right" \| "left" \| "top" \| "iso" \| "uv", pose?: string, frames?: integer }` | `strict` defaults to `true`. Executes `Sculta-Pipe` transactionally with auto-rollback on error or strict invariant failure. Scalar variables persist across calls (and roll back with `tx`); `_`-prefixed mesh vars stay local. Embeds `SPEC_PIPE` in the tool description. Auto-lints with the default profile and appends the critique text to the result. `out` (a path or a list) exports or renders the listed paths in the same call (`.png` also returns inline). `scene: true` includes all named parts; `size` and `view` apply to fused previews. `pose` renders a rig pose or clip (comma list = contact sheet) and `frames` (1 to 64) samples a clip; `frames` without `pose` is an error. |
| `inspect` | `{ topic?: "deform" \| "curves" \| "uv" \| "normals" \| "remesh" \| "scene" \| "rig" \| "motion" \| "character", part?: string, lint?: boolean }` | Precedence: `topic`, then `lint`, then `part`. With none of them, returns compact scene state, invariants, and tags (with a `sync:` line when the scene is stale). `part` returns that part's invariants and compiled features. `lint: true` runs Layer A craftsmanship checks and the pairwise contact graph. With `topic`, returns the domain specification for that topic. The npm `sculta-mcp` schema omits `rig` and `character` (see below). |
| `tx` | `{ action: "checkpoint" \| "rollback" \| "undo" \| "reset", tag?: string }` | `tag` defaults to `"default"` for `checkpoint` and `rollback`. `rollback` without `tag` restores the latest checkpoint. Mutates or restores O(1) `Arc<PolyMesh>` scene snapshots (including scalar variables and `Scene.unit`). `reset` keeps the `--root` limits. |
| `export` | `{ path?: string, paths?: string[], part?: string, scene?: boolean, size?: integer, view?: "quad" \| "front" \| "back" \| "right" \| "left" \| "top" \| "iso" \| "uv", pose?: string, frames?: integer, rigged?: boolean }` | Writes `.glb`, `.step`, `.3mf`, `.stl`, `.obj`, `.svg`, `.blend` (via local Blender bridge), or `.png` (`size` defaults to `512`). Provide `path` and/or a non-empty `paths` array; omitting both returns `ERR: missing 'path' or non-empty 'paths'`. Named `view` selects the PNG camera. When `scene: true`, exports or renders all named parts together. `rigged: true` writes a skinned `.glb` of all parts (needs a `.glb` path and no `part`). `frames` needs `pose`. |

Both servers reject unknown arguments and incorrect types before executing the tool. For example, `"scene": "true"` returns `ERR: 'scene' must be a boolean, got "true"`. Omit optional settings or pass `null` to use their defaults. For exports, choose either a named `part` or `scene: true`. A failed argument check leaves the scene and output files unchanged. An argument the tool does not declare returns `ERR: <tool>: unknown argument '<name>' (valid: ...)` (`crates/sculta-mcp/src/main.rs` `check_known_arguments`; `bin/sculta-mcp.mjs` `unknownArgumentError`).

**npm `sculta-mcp` schema differences** (`bin/sculta-mcp.mjs` `buildToolsSchema`, lines 24-95). The npm server does not declare these, so it refuses them as unknown arguments: `eval.pose`, `eval.frames`, `export.pose`, `export.frames`, `export.rigged`. Its `eval` `view` enum stops at `iso` (no `uv`; the npm `export` `view` is an unchecked string described as `quad|front|back|right|left|top|iso`), and its `inspect.topic` enum has no `rig` or `character`. Native `sculta-mcp` declares all of them.

## JavaScript / TypeScript / Edge WASM API (`sculta`)

Zero runtime dependencies and zero top-level `node:*` imports.

### Package entry points (`package.json` `exports`)

| Import / Condition | Target | Behavior |
| --- | --- | --- |
| `"sculta-3d"` (`workerd`) | `lib/workerd.mjs` | Zero-boilerplate Cloudflare Workers entry; statically imports `../wasm/sculta.wasm`. |
| `"sculta-3d"` (`edge-light`, `fastly`, `browser`) or `"sculta-3d/edge"` | `lib/edge.mjs` | Pure Web-standard loader (zero `node:*` references); accepts `WebAssembly.Module`, `Response`, `Uint8Array`, or URL. |
| `"sculta-3d"` (`node`, `default`) | `lib/index.mjs` | Universal entry with lazy local-file loader for Node.js (`>=18`), Bun, and Deno. |
| `"sculta-3d/workerd"` | `lib/workerd.mjs` | Same entry as the `workerd` condition, importable directly. Statically imports `wasm/sculta.wasm`. |
| `"sculta-3d/sculta.wasm"` / `"sculta-3d/wasm"` | `wasm/sculta.wasm` | Prebuilt `wasm32-unknown-unknown` module (`lib/wasm.d.ts` typed as `WebAssembly.Module`). |

### Top-level functions

| Function | Signature | Return type |
| --- | --- | --- |
| `loadSculta` | `loadSculta(wasmSource?: WasmSource, opts?: LoadScultaOptions)` | `Promise<ScultaEngine>` |
| `evalPipe` | `evalPipe(code: string, opts?: EvalOptions)` | `Promise<ScultaObservation>` |
| `exportMesh` | `exportMesh(code: string, format?: "glb" \| "step" \| "stp" \| "3mf" \| "stl" \| "obj" \| "svg" \| "png", opts?: ExportOptions)` | `Promise<Uint8Array>` |
| `renderPng` | `renderPng(code: string, size?: number, opts?: ExportOptions)` | `Promise<Uint8Array>` |
| `drawSvg` | `drawSvg(code: string, opts?: ExportOptions)` | `Promise<string>` |
| `getSpec` | `getSpec(opts?: SpecOptions)` | `Promise<string>` |
| `getSpecTopic` | `getSpecTopic(topic: string, opts?: TopicOptions)` | `Promise<string>` |

Behaviour notes (`lib/edge.mjs` 514-631):

- `getSpecTopic` / `specTopic` accept `deform`, `curves`, `uv` (or `normals`), `remesh`, `scene`, `rig` (or `pose`), `motion` (or `animation`) and `character` (or `characters`, `soft`), the same list as `sculta spec --topic` (`crates/sculta-lang/src/lib.rs` `spec_topic`). An unknown topic throws. The `lib/index.d.ts` comment lists only the first five.
- `exportMesh` evaluates the script in a fresh session and throws `SCULTA_BOOLEAN_APPROXIMATE` when the scene contains a shifted Boolean (`obs.boolean_approximate`). Use a session to review that case. With `scene: true` it exports all named parts: `png` through `exportScenePngBytes`, `svg` through `exportSceneSvg`, other formats through `exportSceneBytes`. It throws if both `part` and `scene: true` are set.
- `evalPipe`, `exportMesh`, `renderPng` and `drawSvg` each create and free a session. They retry on a fresh engine when the cached one has trapped.

### Exported TypeScript types (`lib/index.d.ts`)

- `WasmSource`: `WebAssembly.Module | WebAssembly.Instance | ScultaEngine | ArrayBuffer | ArrayBufferView | Response | URL | string` (or a `Promise` resolving to any of those).
- `LoadScultaOptions`: `{ fresh?: boolean }` (`fresh: true` creates a new `WebAssembly.Instance` instead of reusing the cached engine).
- `SessionEvalOptions`: `{ dialect?: ScultaDialect; strict?: boolean; unit?: ScultaUnit | string }` (`strict` defaults to `true`, `dialect` defaults to `"pipe"`).
- `EvalOptions extends SessionEvalOptions`: adds `{ wasm?: WasmSource }`.
- `ExportOptions extends EvalOptions`: adds `{ part?: string; scene?: boolean; size?: number; view?: string }`. `view` names a PNG camera (`quad` default, `front`, `back`, `right`, `left`, `top`, `iso`).
- `ScultaExportFormat`: `"glb" | "step" | "stp" | "3mf" | "stl" | "obj" | "svg" | "png"`. `ScultaView` (also `ScultaRenderView`): `"quad" | "front" | "back" | "right" | "left" | "top" | "iso"`. `ScultaUnit`: `"m" | "cm" | "mm" | "um" | "in" | "ft"`. `ScultaDialect`: `"pipe"` plus its aliases, and `"compact"` plus its aliases.
- `ScultaLintReport`: `{ clean: boolean; findings: ScultaLintFinding[]; contacts: ScultaPartContact[]; text: string; critique: string | null }`. `ScultaLintFinding`: `{ severity: "warn" | "info"; code: string; part: string; message: string }`. `ScultaPartContact`: `{ a: string; b: string; kind: "Intersecting" | "FlushContact" | "NearGap" | "Disjoint"; min_distance: number }`.
- `ScultaSyncStatus`: `{ rev: number; stale_render: boolean; stale_export: boolean; parts: number; last_part: string | null; text: string; consumed_helpers?: string[] }`.
- `ScultaFeaturesResult`: `{ part: string; unit: string; text: string; features: ScultaMeshFeatures }`. `ScultaMeshFeatures` holds `bbox_min`, `bbox_max`, `size`, `center`, `surface_area`, `symmetry`, `wall_thickness` (`min`, `median`, `samples`, or `null`), `planes` (`ScultaPlanarRegion[]`) and `cylinders` (`ScultaCylindricalFeature[]`).
- `EngineSpecOptions`: `{ dialect?: ScultaDialect; gbnf?: boolean }`; `SpecOptions extends EngineSpecOptions` adds `{ wasm?: WasmSource }`.
- `TopicOptions`: `{ wasm?: WasmSource }`.
- `ScultaObservation`: `{ ok: boolean; boolean_approximate: boolean; elapsed_ms: number; parts: Record<string, ScultaInvariants>; diff: string; warnings: string[]; text: string }`. `boolean_approximate` is `true` when a shifted Boolean is in the scene history; undo and rollback restore it.
- `ScultaInvariants`: `{ verts, edges, faces, tris, watertight, non_manifold_edges, boundary_edges, euler, genus, consistent_winding, degenerate_faces, nan_verts, components, signed_volume, volume, surface_area, bbox_min, bbox_max, size, tags }`.

### `ScultaEngine`, `ScultaSession`, and isolate trap recovery

- `engine.spec(opts?: EngineSpecOptions): string`: returns the compiled language specification or GBNF grammar.
- `engine.specTopic(topic: string): string`: returns the domain specification for `"deform"`, `"curves"`, `"uv"` / `"normals"`, `"remesh"`, `"scene"`, `"rig"` / `"pose"`, or `"character"` (also `"characters"`, `"soft"`). An unknown topic throws.
- `engine.createSession(): ScultaSession`: allocates a stateful WASM scene session.
- `session.setUnit(unit: ScultaUnit | string): string`: sets the session model unit (`m|cm|mm|um|in|ft`).
- `session.eval(code: string, opts?: SessionEvalOptions): ScultaObservation`: evaluates code against the persistent scene.
- `session.inspect(): ScultaObservation`: returns the current scene observation without mutating state.
- `session.tx(action: "checkpoint" | "rollback" | "undo" | "reset", tag?: string): string`: manages O(1) scene snapshots.
- `session.exportBytes(format, opts?: { part?: string; size?: number; view?: string }): Uint8Array`: exports a single part (`glb`, `step`, `3mf`, `stl`, `obj`, `svg`) or a PNG. `size` (default `512`) and `view` (default `quad`) apply to PNG only. A PNG with a named view goes through `exportViewPngBytes`.
- `session.exportSceneBytes(format = "glb"): Uint8Array`: exports all named parts as one scene. `glb` is a multi-node scene graph. Other formats need a WASM build with `sculta_session_export_scene_format`, and the call throws otherwise.
- `session.insertAsset(name: string, bytes: Uint8Array): string`: stores a `.glb`, `.obj` or `.stl` for `load("name")` inside scripts.
- `session.inspectPart(part: string): string`: the named part's invariants, tags and sync status as text.
- `session.syncStatus(): ScultaSyncStatus`: revision and stale render/export flags.
- `session.lint({ includeRawBox?: boolean }): ScultaLintReport`: Layer A lint and contact graph (see [Lint codes](cli.md#lint-codes)).
- `session.exportScenePngBytes(size = 512, view = "quad"): Uint8Array`: studio PNG of all named parts.
- `session.exportViewPngBytes({ part?, size = 512, view = "quad", scene = false, markRendered = true, transparent = false, labels = true }): Uint8Array`: PNG of one part or the whole scene. `transparent` and `labels = false` need the newer `sculta_session_export_view_png_opts` export, and the call throws otherwise.
- `session.markRendered(): void`: records that the current revision was rendered, so `syncStatus()` stops reporting it stale.
- `session.exportSceneSvg(): string`: 1200x900 blueprint of all named parts.
- `session.features(part?: string): ScultaFeaturesResult`: compiled features of a part (cached in the engine).
- `session.invariants(part?: string): ScultaInvariants`: returns structured invariants for the specified or last-modified part.
- `session.free(): void`: releases the WASM-allocated session handle.
- **Trap recovery:** If any WASM call throws `WebAssembly.RuntimeError` (e.g. out-of-memory), `ScultaEngine` automatically evicts itself from internal caches so subsequent calls instantiate a clean `WebAssembly.Instance`.

### WASM boundary (`crates/sculta-wasm`, `lib/edge.mjs`)

- `crates/sculta-wasm/src/lib.rs` exports a C ABI (`#[no_mangle] extern "C"`), not wasm-bindgen. `lib/edge.mjs` is the supported wrapper; the raw export names are internal to it.
- Load-time check: `sculta_boolean_nudge_policy_version()` must return `2` (`crates/sculta-wasm/src/lib.rs` line 13-14). `lib/edge.mjs` line 61-62 throws `SCULTA_WASM_POLICY_MISMATCH` otherwise.
- Pointers and lengths crossing the boundary (the `sculta_alloc` result, and the result pointer and length) are read as unsigned 32-bit values with `>>> 0` (`lib/edge.mjs` lines 97, 118-119). A WASM memory above 2 GiB therefore addresses correctly. PNG sizes are checked as `u32` by `previewSize` (`lib/edge.mjs` lines 45-50).
- Raw exports, as named in `crates/sculta-wasm/src/lib.rs`: `sculta_alloc`, `sculta_dealloc`, `sculta_result_ptr`, `sculta_result_len`, `sculta_result_is_err`, `sculta_spec`, `sculta_spec_topic`, `sculta_session_new`, `sculta_session_free`, `sculta_session_set_unit`, `sculta_session_insert_asset`, `sculta_session_eval`, `sculta_session_eval_with_unit`, `sculta_session_inspect`, `sculta_session_inspect_part`, `sculta_session_sync_status`, `sculta_session_lint`, `sculta_session_tx`, `sculta_session_export`, `sculta_session_export_scene`, `sculta_session_export_scene_format`, `sculta_session_export_png_view`, `sculta_session_export_scene_png`, `sculta_session_export_view_png`, `sculta_session_export_view_png_opts`, `sculta_session_export_scene_png_view`, `sculta_session_mark_rendered`, `sculta_session_export_scene_svg`, `sculta_session_invariants`, `sculta_session_features`.

## `sculta-server` HTTP/1.1 API (opt-in crate)

Binary built with `cargo build --profile static-release -p sculta-server` (excluded from `default-members`).

### Configuration

| CLI flag | Environment variable | Default | Constraints |
| --- | --- | --- | --- |
| `--bind`, `-b` | `SCULTA_BIND` | `127.0.0.1:8080` (`Dockerfile` sets `0.0.0.0:8080`) | TCP `host:port` bind address. |
| `--workers`, `-w` | `SCULTA_WORKERS` | `available_parallelism().clamp(1, 8)` | Clamped to `1..=64`. |

Each connection serves one request and then closes (`Connection: close`).

### Routes

| Method and path | Request | Response |
| --- | --- | --- |
| `GET /health` | None | `200 OK` JSON: `{"status":"ok","version":"0.4.6","workers":N}` |
| `GET /spec` | Optional query: `topic=<name>` (checked first; an unknown topic gets `400` JSON), else exact `gbnf=1`, else exact `dialect=compact`, else the Pipe spec. Topic names are those of `sculta spec --topic`, including `rig`, `pose`, `character`, `characters`, `soft` and `normals`. | `200 OK` `text/plain; charset=utf-8` |
| `POST /v1/eval` | JSON `{ code, strict?, dialect?, format?, size?, part?, unit?, assets? }`. `strict` defaults to `true`; `dialect` is `pipe` (default) or `compact`; `assets` maps names to base64 bytes for `load("name")`; host-disk `load()` is disabled. | `format="json"` (default) returns JSON (`ok`, `boolean_approximate`, `elapsed_ms`, `text`, `parts`, `diff`, `warnings`); `format="text"` returns `text/plain`; `glb`, `obj`, `stl`, `3mf`, `step`/`stp`, `png`, `svg` return binary + `X-Sculta-*` headers. A script error is `422`; an invalid `dialect`, `unit` or base64 asset is `400`. A binary format with a shifted Boolean is `422` with `SCULTA_BOOLEAN_APPROXIMATE`. `size` (default `512`) applies to `png`. |
| `POST /v1/process` | JSON `{ asset_base64, input_format?, output_format?, size?, yup?, scale?, center_z0?, decimate?, target_faces?, unit? }`. `input_format` and `output_format` default to `"glb"`; `size` (default `512`) applies to `png`; `unit` is the output model unit. | `scale` accepts a uniform number or `[sx, sy, sz]`; `target_faces` works with or without `decimate`. Returns binary mesh/render + `X-Sculta-*` headers. `400` for invalid JSON, a missing or bad `asset_base64`, a bad `unit` or `scale`, or an unsupported output; `422` if the input cannot be imported or decimation fails. |
| Any other method or path | None | `404 Not Found` JSON that lists the valid endpoints. |

### Binary response headers

- `X-Sculta-Exec-Ms`: execution duration in milliseconds.
- `X-Sculta-Watertight`: `true` or `false`.
- `X-Sculta-NonManifold`: integer count of non-manifold edges.
- `X-Sculta-Verts`: integer vertex count.
- `X-Sculta-Faces`: integer face count.

### Hardcoded limits and error status codes

| Limit / guard | Value in `crates/sculta-server/src/main.rs` | HTTP status on violation |
| --- | --- | --- |
| Host filesystem access | `scene.allow_fs_import = false` (assets via base64 only) | `422 Unprocessable Entity` |
| Max statements per request | `scene.max_statements = 1_024` | `422 Unprocessable Entity` |
| Max request body size | `MAX_BODY_BYTES = 16 MiB` (`16 * 1024 * 1024`) | `413 Payload Too Large` |
| Max header line / header count | `16 KiB` per line, `128` lines, `64` unique headers | `431 Request Header Fields Too Large` |
| Chunked request bodies | Rejected (`Content-Length` required) | `501 Not Implemented` |
| Invalid `Content-Length` header | Digits only | `400 Bad Request` |
| Repeated `Content-Length`, or one alongside `Transfer-Encoding` | Rejected | `400 Bad Request` |
| Request not fully read within the read deadline | `REQUEST_READ_DEADLINE` (15 s), counted from connection accept (`handle_connection`) | `408 Request Timeout` (headers and body; `send_read_line_error`) |
| Worker queue capacity | `workers * 8` bounded `sync_channel` | `503 Service Unavailable` with `Retry-After: 1` |
| Socket read/write timeouts | `15` seconds each | Connection closed |
| Worker panic recovery | `std::panic::catch_unwind` | `500 Internal Server Error` |
