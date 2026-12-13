// Node binding tests: `node --test` after building the native module
// (`npm run build:debug`).
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const { Engine, BloomcastError, version } = require("../index.js");
const fixture = (name, file) => readFileSync(new URL(`../../../fixtures/${name}/${file}`, import.meta.url));
const json = (name) => JSON.parse(fixture(name, "data.json").toString("utf8"));

test("version is exported", () => {
  assert.match(version(), /^\d+\.\d+\.\d+/);
});

test("compile + render a fixture gives a DOCX", () => {
  const engine = new Engine({ strict: true });
  const template = engine.compile(fixture("formatters-vi", "template.docx"));
  const docx = template.render(json("formatters-vi"));
  assert.ok(Buffer.isBuffer(docx));
  assert.equal(docx.subarray(0, 2).toString(), "PK");
  // Same input, same bytes.
  assert.deepEqual(template.render(json("formatters-vi")), docx);
});

test("renderWithReport returns warnings", () => {
  const template = new Engine().compile(fixture("formatters-vi", "template.docx"));
  const { docx, warnings } = template.renderWithReport({});
  assert.equal(docx.subarray(0, 2).toString(), "PK");
  assert.ok(warnings.length > 0);
  assert.equal(warnings[0].code, "W101");
  assert.equal(warnings[0].location.part, "word/document.xml");
  assert.equal(typeof warnings[0].message, "string");
});

test("renderAsync does not block and gives the same bytes", async () => {
  const template = new Engine().compile(fixture("invoice-basic", "template.docx"));
  const [a, b] = await Promise.all([
    template.renderAsync(json("invoice-basic")),
    template.renderAsync(json("invoice-basic")),
  ]);
  assert.deepEqual(a, b);
  assert.deepEqual(a, template.render(json("invoice-basic")));
});

test("strict data errors throw a BloomcastError with diagnostics", () => {
  const template = new Engine({ strict: true }).compile(fixture("formatters-vi", "template.docx"));
  assert.throws(() => template.render({}), (err) => {
    assert.ok(err instanceof BloomcastError);
    assert.ok(err instanceof Error);
    assert.equal(err.code, "E011");
    assert.equal(err.diagnostics[0].code, "E011");
    assert.match(err.message, /E011/);
    return true;
  });
});

test("compile errors throw with locations; bad files and options too", () => {
  const engine = new Engine();
  assert.throws(() => engine.compile(Buffer.from("not a docx")), (err) => err instanceof BloomcastError && err.code === "E006");
  assert.throws(() => new Engine({ locale: "xx" }).compile(fixture("formatters-vi", "template.docx")),
    (err) => err.code === "E010");
  assert.throws(() => new Engine({ delimiters: ["", "}}"] }), (err) => err.code === "E010");
});

test("lint reports without throwing", () => {
  const engine = new Engine();
  const clean = engine.lint(fixture("invoice-basic", "template.docx"));
  assert.equal(clean.ok, true);
  assert.deepEqual(clean.errors, []);
  const template = engine.compile(fixture("invoice-basic", "template.docx"));
  assert.deepEqual(template.lint(), clean);
});

test("locale option and stripComments", () => {
  const template = new Engine({ locale: "en-US", stripComments: false })
    .compile(fixture("comments-stripped", "template.docx"));
  const { warnings } = template.renderWithReport(json("comments-stripped"));
  assert.ok(template.lint().warnings.some((w) => w.code === "W104"));
  assert.ok(Array.isArray(warnings));
});

test("data must be an object (or omitted)", () => {
  const template = new Engine().compile(fixture("invoice-basic", "template.docx"));
  assert.equal(template.render().subarray(0, 2).toString(), "PK");
  assert.throws(() => template.render(42), TypeError);
});

test("templates are reusable across engines' lifetimes", () => {
  let template = new Engine().compile(fixture("images", "template.docx"));
  const docx = template.render(json("images"));
  assert.ok(docx.length > 1000);
});

test("schema and data checks", () => {
  const template = new Engine().compile(fixture("invoice-basic", "template.docx"));
  const schema = template.schema();
  assert.equal(schema.type, "object");
  assert.ok(schema.required.includes("items"));
  assert.deepEqual(template.lint(json("invoice-basic")).warnings, []);
  const report = template.lint({ items: [{}] });
  assert.equal(report.ok, true);
  assert.ok(report.warnings.some((w) => w.code === "W101" && w.message.startsWith("/items/0/")));
  assert.throws(() => template.lint([]));
  const strict = new Engine({ strict: true }).compile(fixture("invoice-basic", "template.docx"));
  assert.equal(strict.lint({}).ok, false);
});
