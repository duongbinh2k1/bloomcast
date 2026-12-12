// Copies the cargo-built library next to index.js as docgen.<platform>-<arch>[-musl].node.
// Usage: node scripts-copy.mjs <profile> [rust target triple]
import { copyFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { join } from "node:path";

const profile = process.argv[2] ?? "release";
const triple = process.argv[3];
const here = fileURLToPath(new URL(".", import.meta.url));
const target = process.env.CARGO_TARGET_DIR ?? join(here, "..", "..", "target");
const musl = triple?.includes("musl") ? "-musl" : "";
const file = { darwin: "libdocgen_node.dylib", win32: "docgen_node.dll" }[process.platform] ?? "libdocgen_node.so";
const out = join(here, `docgen.${process.platform}-${process.arch}${musl}.node`);
copyFileSync(join(target, ...(triple ? [triple] : []), profile, file), out);
console.log(`copied ${file} → ${out}`);
