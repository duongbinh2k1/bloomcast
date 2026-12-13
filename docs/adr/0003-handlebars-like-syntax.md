# ADR-0003: Handlebars-like syntax with `{{ }}`

**Status:** Accepted (delimiter confirmed on real templates, 2026-12-12) · **Date:** 2026-12-12

## Context
Template authors are business users; developers need a familiar syntax. Single `{ }` easily collides with real content.

## Decision
- Default delimiter `{{ }}`, configurable.
- Blocks: `{{#each}}`, `{{#if}}`, `{{else}}`, `{{/...}}`; helper variables `@index`, `@first`…
- Pipe-style formatters `|` (borrowed from Jinja/Liquid) because they read easily for non-developers.
- Images `{{%...}}`, rich text `{{~...}}`, comments `{{! }}`, partials `{{> }}`.
- No arbitrary function calls, no file/network access from templates.

## Consequences
- Specified in the [template guide](../en/guide/templates.md).
- Not 100% Handlebars-compatible; the differences are documented.
