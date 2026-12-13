"use strict";
// Loads the native module and turns its structured errors into BloomcastError.
const { existsSync } = require("node:fs");
const { join } = require("node:path");

const MARKER = "BLOOMCAST_ERROR:";

/** Linux with musl libc (Alpine) needs its own build. */
function isMusl() {
  if (process.platform !== "linux") return false;
  const report = typeof process.report?.getReport === "function" ? process.report.getReport() : null;
  return !report?.header?.glibcVersionRuntime;
}

function loadNative() {
  const target = `${process.platform}-${process.arch}${isMusl() ? "-musl" : ""}`;
  const candidates = [`bloomcast.${target}.node`, "bloomcast.node"];
  for (const name of candidates) {
    const path = join(__dirname, name);
    if (existsSync(path)) return require(path);
  }
  throw new Error(
    `bloomcast: no native module for ${target} (looked for ${candidates.join(", ")}); run "npm run build"`,
  );
}

const native = loadNative();

class BloomcastError extends Error {
  constructor(payload) {
    super(payload.message);
    this.name = "BloomcastError";
    /** First error code, e.g. "E001". */
    this.code = payload.code;
    /** Errors then warnings, each { code, message, location }. */
    this.diagnostics = payload.diagnostics;
  }
}

function translate(error) {
  if (error instanceof Error && typeof error.message === "string" && error.message.startsWith(MARKER)) {
    return new BloomcastError(JSON.parse(error.message.slice(MARKER.length)));
  }
  if (error instanceof Error && error.code === "InvalidArg") {
    return new TypeError(error.message);
  }
  return error;
}

function guard(fn) {
  return function (...args) {
    try {
      const result = fn.apply(this, args);
      return result instanceof Promise ? result.catch((e) => { throw translate(e); }) : result;
    } catch (error) {
      throw translate(error);
    }
  };
}

class Template {
  #inner;
  constructor(inner) {
    this.#inner = inner;
  }
  render(data) { return guard(() => this.#inner.render(data))(); }
  renderWithReport(data) { return guard(() => this.#inner.renderWithReport(data))(); }
  renderAsync(data) { return guard(() => this.#inner.renderAsync(data))(); }
  lint(data) { return guard(() => this.#inner.lint(data))(); }
  schema() { return this.#inner.schema(); }
}

class Engine {
  #inner;
  constructor(options) {
    this.#inner = guard(() => new native.Engine(options))();
  }
  compile(template) { return new Template(guard(() => this.#inner.compile(template))()); }
  lint(template) { return guard(() => this.#inner.lint(template))(); }
}

module.exports = { Engine, Template, BloomcastError, version: native.version };
