# Fuzzing image: nightly Rust + cargo-fuzz, so hosts without rustup can fuzz.
# The repository is mounted at /src; corpora and crash artifacts land in the
# (git-ignored) crates/*/fuzz/{corpus,artifacts} folders. See docker/fuzz.sh.
FROM docker.io/rustlang/rust:nightly-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends g++ \
    && rm -rf /var/lib/apt/lists/*
RUN cargo install --locked cargo-fuzz
WORKDIR /src
