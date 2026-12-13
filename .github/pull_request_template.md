## What and why

<!-- What this changes and the problem it solves. Link the issue: Fixes #… -->

## How it was tested

<!-- Tests added or changed, and commands you ran. -->

## Checklist

- [ ] `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass
- [ ] Syntax changes update `docs/en/guide/templates.md` (and `docs/vi/`) and add a fixture under `fixtures/`
- [ ] Renderer changes keep the golden fixtures passing; updated goldens were reviewed
- [ ] Design changes have an ADR in `docs/adr/`
- [ ] No real documents, names or data from an organization are included
