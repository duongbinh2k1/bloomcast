# Contributing to Bloomcast

Thanks for helping. This page explains how to set up, what a good change looks like, and the few rules that keep Bloomcast trustworthy.

## Before you start

- For anything larger than a small fix, open an issue or a discussion first, so we can agree on the approach before you write code.
- Read the [docs index](docs/en/index.md). The [template guide](docs/en/guide/templates.md) is the source of truth for syntax; [Design](docs/en/DESIGN.md) explains the pipeline and the OOXML pitfalls it handles.
- Settled decisions are in [`docs/adr/`](docs/adr/). To change one, propose a new ADR rather than editing the old one.

## Set up

You need Rust 1.92 or newer (the engine, CLI and bindings themselves support 1.89; CI checks both). Optional: Node 22+, Python 3.10+ and Java 8+ with Maven for the bindings, Docker or Podman for the server, Gotenberg, fuzzing and the WASM build.

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all
```

Other useful commands:

| Command | What it does |
|---|---|
| `cargo bench -p bloomcast-core --bench render` | Compile/render benchmarks; save a baseline before a renderer change and compare after (`docs/en/testing.md` §Benchmarks) |
| `cargo test -p bloomcast-core --test fixtures` | Golden fixtures; `UPDATE_GOLDEN=1` rewrites the changed `expected.*` files and lists them |
| `cargo run -p bloomcast-core --example build_fixture -- fixtures/<case>` | Packs a fixture's `src/` into its template |
| `cargo run -p bloomcast-cli -- lint t.docx` | Lint a template |
| `cargo run --release -p bloomcast-typst --example topdf -- in.docx out.pdf --fonts DIR` | Convert one file with the Typst backend, with timings |
| `cargo run --release -p bloomcast-fidelity -- compare ref.pdf cand.pdf` | Score a PDF against a reference |
| `cd bindings/node && npm run build:debug && npm test` | Node binding |
| `cd bindings/python && maturin develop && python -m unittest discover -s tests` | Python binding |
| `cargo build -p bloomcast-java && sh bindings/java/copy-native.sh && (cd bindings/java && mvn test)` | Java binding |
| `podman compose -f docker/compose.yaml [-f docker/compose.libreoffice.yaml] up -d --build` | Server on :8080, with Gotenberg when the second file is given |
| `cd site && pnpm install && pnpm dev` | Docs site preview; `pnpm build` fails on a dead link |

## Making a change

- **Formatting must never be lost.** Every renderer change needs golden XML or visual tests ([testing](docs/en/testing.md)). When you update goldens, review each listed part before committing.
- **New syntax** updates `docs/en/guide/templates.md` and adds a fixture under `fixtures/`, built from scratch with made-up data.
- **Templates are untrusted input.** No code execution, no file or network access from a template, no panics on bad input. New parsers of untrusted bytes get a fuzz target.
- **The core stays pure.** `bloomcast-core` does no file or network I/O and must build for `wasm32-unknown-unknown`.
- **Never commit real documents** from your organization or anyone else's: not the files, not their names, field names or text. Reduce problems to synthetic templates.
- **Docs are bilingual.** English in `docs/en/` is the source of truth; update `docs/vi/` in the same change, or say in the pull request that the translation is pending. ADRs and the roadmap are English only.
- **Code from other projects.** Reading other engines to learn is fine. If you copy a substantial passage from an Apache-2.0 or MIT project, credit it and keep its license notice at the top of the file. Never copy code from LGPL or source-available projects (for example docxtpl or Carbone).
- Commits follow [Conventional Commits](https://www.conventionalcommits.org/) (`feat:`, `fix:`, `docs:`, `test:`…). Keep each pull request to one concern.

## Design changes

A change to the architecture, a public API, the template syntax or a security boundary needs an ADR: copy [`docs/adr/0000-template.md`](docs/adr/0000-template.md) to the next number and fill it in with the pull request.

## Releasing

Maintainers:

1. Set `version` in `[workspace.package]` and in each `bloomcast-*` entry of `[workspace.dependencies]` (root `Cargo.toml`), `bindings/node/package.json`, `<revision>` in `bindings/java/pom.xml` and `crates/server/src/openapi.json`. Pre-releases use a suffix: `0.1.0-alpha.1` (the Python wheel becomes `0.1.0a1`).
2. Rename `## [Unreleased]` in `CHANGELOG.md` to `## [x.y.z] — date` and commit.
3. Check the crates package: `cargo publish --dry-run -p bloomcast-ooxml -p bloomcast-core -p bloomcast-convert -p bloomcast-typst -p bloomcast-cli -p bloomcast-server`.
4. Push a tag `vx.y.z`. The [release workflow](.github/workflows/release.yml) builds the archives, wheels, Node prebuilds, the Java jar and images, signs them, publishes the GitHub release with that changelog section as its notes (a pre-release when the tag has a `-` suffix), then uploads the wheels and sdist to PyPI by trusted publishing (the `pypi` environment; no token) `@bloomcast/node` to npm the same way (the `npm` environment, dist-tag `next` for pre-releases), once the repository variable `NPM_PUBLISH` is `true`, and the crates to crates.io (step 5).
5. crates.io: the `crates-io` job publishes the six crates by trusted publishing (the `crates-io` environment; no token). Only these six are published; the bindings and `bloomcast-fidelity` keep `publish = false`. A **new** crate is published by hand the first time, since crates.io sets up trusted publishing only on a crate that exists: on crates.io verify your email and make an API token with the `publish-new` scope, `cargo login`, `cargo publish -p <crate>` (crates.io allows about five new crates in a row, then one every ten minutes); then on the crate's Settings → Trusted Publishing add GitHub, `duongbinh2k1/bloomcast`, workflow `release.yml`, environment `crates-io`, and delete the token.
6. npm, the first time only: npm sets up trusted publishing only on a package that exists, so publish the first version by hand. Download the seven `bloomcast.*.node` files from the GitHub release into `bindings/node/`, `npm login`, then `npm publish --tag next` there (`latest` for a stable version). On npmjs.com, under the package's settings, add a trusted publisher: GitHub Actions, `duongbinh2k1/bloomcast`, workflow `release.yml`, environment `npm`. Then set the repository variable `NPM_PUBLISH=true` so later tags publish on their own.

Run the workflow by hand (`workflow_dispatch`) to try a change without publishing.

## Code of conduct

This project follows the [code of conduct](CODE_OF_CONDUCT.md). By contributing you agree that your work is licensed under [Apache-2.0](LICENSE).
