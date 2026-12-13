# WASM build image: stable Rust with the wasm32 target and the
# wasm-bindgen CLI matching bindings/wasm (keep the versions in step), so
# hosts without rustup can build the WASM package. See docker/wasm.sh.
FROM docker.io/library/rust:1-slim
RUN rustup target add wasm32-unknown-unknown \
    && cargo install --locked wasm-bindgen-cli --version 0.2.130 \
    && rm -rf /usr/local/cargo/registry
WORKDIR /src
