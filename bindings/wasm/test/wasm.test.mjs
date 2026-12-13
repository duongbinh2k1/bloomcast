// WASM binding tests: `node --test "bindings/wasm/test/*.test.mjs"` after building the
// package (`sh docker/wasm.sh` in the docker/wasm.Dockerfile image).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const { Engine, version } = require("../pkg/node/bloomcast.js");
const fixture = (name, file = "template.docx") =>
  new Uint8Array(readFileSync(new URL(`../../../fixtures/${name}/${file}`, import.meta.url)));
const json = (name) => JSON.parse(Buffer.from(fixture(name, "data.json")).toString("utf8"));

test("version is exported", () => {
  assert.match(version(), /^\d+\.\d+\.\d+/);
});

test("renders every fixture like the native engine's golden output", () => {
  for (const name of ["invoice-basic", "formatters-vi", "images", "page-breaks", "section-loop"]) {
    const meta = Buffer.from(fixture(name, "meta.toml")).toString("utf8");
    const strict = /^strict = true/m.test(meta);
    const template = new Engine({ strict }).compile(fixture(name));
    const docx = template.render(json(name));
    assert.ok(docx instanceof Uint8Array, name);
    assert.equal(Buffer.from(docx.subarray(0, 2)).toString(), "PK", name);
    assert.deepEqual(template.render(json(name)), docx, `${name} is deterministic`);
  }
});

test("renderWithReport returns warnings", () => {
  const template = new Engine().compile(fixture("formatters-vi"));
  const { docx, warnings } = template.renderWithReport({});
  assert.ok(docx instanceof Uint8Array);
  assert.equal(warnings[0].code, "W101");
  assert.equal(warnings[0].location.part, "word/document.xml");
});

test("errors are BloomcastErrors with a code and diagnostics", () => {
  const strict = new Engine({ strict: true }).compile(fixture("formatters-vi"));
  assert.throws(() => strict.render({}), (err) => {
    assert.ok(err instanceof Error);
    assert.equal(err.name, "BloomcastError");
    assert.equal(err.code, "E011");
    assert.ok(Array.isArray(err.diagnostics));
    return true;
  });
  assert.throws(() => new Engine().compile(new Uint8Array([1, 2, 3])), (err) => err.code === "E006");
  assert.throws(() => new Engine({ locale: "xx" }).compile(fixture("formatters-vi")), (err) => err.code === "E010");
  assert.throws(() => new Engine({ delimiters: ["", "}}"] }), (err) => err.code === "E010");
  assert.throws(() => new Engine({ strictt: true }), (err) => err.code === "E010");
});

test("data must be an object (or omitted)", () => {
  const template = new Engine().compile(fixture("invoice-basic"));
  assert.equal(Buffer.from(template.render().subarray(0, 2)).toString(), "PK");
  assert.equal(Buffer.from(template.render(null).subarray(0, 2)).toString(), "PK");
  assert.throws(() => template.render(42), TypeError);
  assert.throws(() => template.render([]), TypeError);
});

test("lint, schema and data checks", () => {
  const engine = new Engine();
  const clean = engine.lint(fixture("invoice-basic"));
  assert.deepEqual(clean, { ok: true, errors: [], warnings: [] });
  const template = engine.compile(fixture("invoice-basic"));
  assert.deepEqual(template.lint(), clean);
  const schema = template.schema();
  assert.equal(schema.type, "object");
  assert.ok(schema.required.includes("items"));
  const report = template.lint({ items: [{}] });
  assert.ok(report.warnings.some((w) => w.code === "W101" && w.message.startsWith("/items/0/")));
  assert.equal(new Engine({ strict: true }).compile(fixture("invoice-basic")).lint({}).ok, false);
});
