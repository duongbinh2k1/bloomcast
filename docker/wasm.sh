#!/bin/sh
# Builds bindings/wasm into bindings/wasm/pkg/{node,web}: run inside the
# image from docker/wasm.Dockerfile with the repository mounted at /src.
set -eu
cargo build --release --locked -p bloomcast-wasm --target wasm32-unknown-unknown \
    --target-dir "${CARGO_TARGET_DIR:-/target}"
wasm="${CARGO_TARGET_DIR:-/target}/wasm32-unknown-unknown/release/bloomcast_wasm.wasm"
for target in nodejs web; do
    out="bindings/wasm/pkg/$( [ "$target" = nodejs ] && echo node || echo web )"
    wasm-bindgen --target "$target" --out-dir "$out" --out-name bloomcast "$wasm"
done
ls -l bindings/wasm/pkg/node bindings/wasm/pkg/web
