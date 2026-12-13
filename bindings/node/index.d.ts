/// <reference types="node" />

export interface EngineOptions {
  /** `"vi-VN"` (default) or `"en-US"`. */
  locale?: string;
  /** Missing or wrong data throws (E011) instead of a warning. */
  strict?: boolean;
  /** Remove the template's comments from the output (default `true`). */
  stripComments?: boolean;
  /** Tag delimiters, default `["{{", "}}"]`. */
  delimiters?: [open: string, close: string];
}

export interface TableCell {
  table: number;
  row: number;
  cell: number;
}

export interface Location {
  part: string;
  /** 1-based; 0 for data problems found while rendering. */
  paragraph: number;
  table: TableCell | null;
  snippet: string;
}

export interface Diagnostic {
  /** `E…` errors, `W…` warnings (see docs/en/guide/templates.md §9). */
  code: string;
  message: string;
  location: Location;
}

export interface LintReport {
  ok: boolean;
  errors: Diagnostic[];
  warnings: Diagnostic[];
}

export interface RenderReport {
  docx: Buffer;
  warnings: Diagnostic[];
}

/** Thrown for template errors, data errors in strict mode, bad files and options. */
export class BloomcastError extends Error {
  name: "BloomcastError";
  /** First error code, e.g. `"E001"`. */
  code: string;
  /** Errors then warnings. */
  diagnostics: Diagnostic[];
}

export type Data = Record<string, unknown>;

export class Template {
  private constructor();
  /** The rendered DOCX (warnings are dropped; see `renderWithReport`). */
  render(data?: Data): Buffer;
  renderWithReport(data?: Data): RenderReport;
  /** Renders on the libuv thread pool. */
  renderAsync(data?: Data): Promise<Buffer>;
  /**
   * Compile warnings; with `data`, also its problems against what the
   * template expects (W101 missing, W102 wrong type; E011 in strict mode),
   * located by JSON Pointer, including tags a condition would skip.
   */
  lint(data?: Data): LintReport;
  /** The JSON Schema (draft 2020-12) of the data the template expects. */
  schema(): Record<string, unknown>;
}

export class Engine {
  constructor(options?: EngineOptions);
  /** Throws `BloomcastError` when the template has errors. */
  compile(template: Buffer | Uint8Array): Template;
  /** Errors and warnings without throwing on template errors. */
  lint(template: Buffer | Uint8Array): LintReport;
}

export function version(): string;
