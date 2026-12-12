# ADR-0003: Handlebars-like syntax with `{{ }}`

> Tiếng Việt: [../vi/adr/0003-syntax-handlebars-like.md](../vi/adr/0003-syntax-handlebars-like.md)

- Status: Accepted (to be revisited after user testing)
- Date: 2026-12-12

## Context
Template authors are business users; developers need a familiar syntax. Single `{ }` easily collides with real content.

## Decision
- Default delimiter `{{ }}`, configurable.
- Blocks: `{{#each}}`, `{{#if}}`, `{{else}}`, `{{/...}}`; helper variables `@index`, `@first`…
- Pipe-style formatters `|` (borrowed from Jinja/Liquid) because they read easily for non-developers.
- Images `{{%...}}`, rich text `{{~...}}`, comments `{{! }}`, partials `{{> }}`.
- No arbitrary function calls, no file/network access from templates.

## Consequences
- Specified in `04-template-syntax.md`.
- Not 100% Handlebars-compatible; the differences are documented.
