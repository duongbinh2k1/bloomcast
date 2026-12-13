# bloomcast (working name)

A truly open-source Office template engine: fill JSON data into Word templates and get DOCX/PDF back, keeping the template's formatting. Apache-2.0.

**Status:** early development (M0/v0.1). Nothing is published yet; the name `bloomcast` is temporary.

- Design docs: [`docs/`](docs/README.md) (English, source of truth) · [`docs/vi/`](docs/vi/README.md) (Tiếng Việt)
- Template syntax: [`docs/04-template-syntax.md`](docs/04-template-syntax.md)

## Development

```bash
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo build -p bloomcast-core --target wasm32-unknown-unknown
```

## License

Apache-2.0, see [LICENSE](LICENSE).
