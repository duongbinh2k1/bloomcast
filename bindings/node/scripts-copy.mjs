// Copies the cargo-built library next to index.js as bloomcast.<platform>-<arch>[-musl].node.
// Usage: node scripts-copy.mjs <profile> [rust target triple]
import { copyFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { join } from "node:path";

const profile = process.argv[2] ?? "release";
const triple = process.argv[3];
const here = fileURLToPath(new URL(".", import.meta.url));
const target = process.env.CARGO_TARGET_DIR ?? join(here, "..", "..", "target");
// Named for the target, not the machine: a cross build (x86_64 macOS on an
// arm64 runner) must not take the host's name.
const platform = !triple ? process.platform
  : triple.includes("apple-darwin") ? "darwin" : triple.includes("windows") ? "win32" : "linux";
const arch = !triple ? process.arch : triple.startsWith("x86_64") ? "x64" : triple.startsWith("aarch64") ? "arm64" : null;
if (!arch) throw new Error(`unknown target ${triple}`);
const musl = triple?.includes("musl") ? "-musl" : "";
const file = { darwin: "libbloomcast_node.dylib", win32: "bloomcast_node.dll" }[platform] ?? "libbloomcast_node.so";
const out = join(here, `bloomcast.${platform}-${arch}${musl}.node`);
copyFileSync(join(target, ...(triple ? [triple] : []), profile, file), out);
console.log(`copied ${file} → ${out}`);
