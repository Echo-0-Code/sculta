// lib/index.d.ts must declare what the library actually returns and exposes.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { loadSculta, ScultaEngine, ScultaSession } from "../lib/index.mjs";

const types = await readFile(new URL("../lib/index.d.ts", import.meta.url), "utf-8");
function declared(header) {
  const body = types.replace(/\r\n/g, "\n").split(`${header} {\n`)[1]?.split("\n}\n")[0];
  assert.ok(body, `${header} not found in lib/index.d.ts`);
  return new Set([...body.matchAll(/^  (\w+)\??[(:]/gm)].map((m) => m[1]));
}
function assertDeclared(header, names) {
  const known = declared(header);
  assert.deepEqual(names.filter((name) => !known.has(name)), [], `${header} is missing members`);
}

for (const type of [ScultaEngine, ScultaSession]) {
  const methods = Object.getOwnPropertyNames(type.prototype)
    .filter((name) => name !== "constructor" && !name.startsWith("_"));
  assertDeclared(`export class ${type.name}`, methods);
}

const session = (await loadSculta()).createSession();
session.eval("a = box(1, 1, 1)");
assertDeclared("export interface ScultaInvariants", Object.keys(session.invariants("a")));
session.free();
console.log("PASS: lib/index.d.ts declares the runtime members");
