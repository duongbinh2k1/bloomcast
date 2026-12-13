# Contributing

Thanks for your interest! bloomcast is early; read [`docs/README.md`](docs/README.md) first.

- **Docs are bilingual.** English in `docs/` is the source of truth; update the Vietnamese copy in `docs/vi/` in the same change.
- **Decisions** live in `docs/adr/`. To change one, add a new ADR (both languages) instead of editing an old one.
- **New syntax** needs an update to `docs/04-template-syntax.md` and a fixture in `fixtures/`.
- **Renderer changes** need golden XML or visual tests (`docs/08-testing-fidelity.md`); the engine must never lose template formatting.
- **Never commit real templates** from your organization or anyone else's. Fixtures use made-up data only.
- Before opening a PR:

  ```bash
  cargo fmt --all
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace
  ```

- Commits follow [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `docs:` …).

By contributing you agree your work is licensed under Apache-2.0.
