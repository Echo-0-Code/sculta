// The checked-in wasm/sculta.wasm must teach the same language as the Rust source.
// A mismatch means it is stale: run `npm run build:wasm` and commit the result.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { loadSculta } from "../lib/index.mjs";

const source = await readFile(new URL("../crates/sculta-lang/src/lib.rs", import.meta.url), "utf-8");
const spec = source.replace(/\r\n/g, "\n").match(/pub const SPEC_PIPE: &str = r#"([\s\S]*?)"#;/);
assert.ok(spec, "SPEC_PIPE not found in crates/sculta-lang/src/lib.rs");

const engine = await loadSculta();
assert.ok(
  engine.spec() === spec[1],
  "wasm/sculta.wasm is older than crates/sculta-lang: run `npm run build:wasm`"
);
console.log("PASS: wasm/sculta.wasm matches the source spec");
