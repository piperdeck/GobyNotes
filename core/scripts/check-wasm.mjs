// Checks the WebAssembly build from Node, as the server will use it: node core/scripts/check-wasm.mjs
import assert from "node:assert/strict";
import { createRequire } from "node:module";
const core = createRequire(import.meta.url)("../build/wasm/stickler_core.js");

const doc = core.noteDocument("a😀b", "piper");
assert.equal(core.noteDocumentText(doc), "a😀b");
assert.throws(() => core.noteDocumentText(new Uint8Array([1, 2, 3])), /not a note document/);
console.log(`✓ stickler-core ${core.coreVersion()} from WebAssembly`);
