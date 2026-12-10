#!/bin/sh
# Compiles the engine to WebAssembly and puts it next to the page.
set -e
cd "$(dirname "$0")"
rustup target add wasm32-unknown-unknown >/dev/null 2>&1 || true
(cd wasm && cargo build --release --target wasm32-unknown-unknown)
cp wasm/target/wasm32-unknown-unknown/release/weight_class_viewer_wasm.wasm engine.wasm
echo "built viewer/engine.wasm ($(wc -c < engine.wasm) bytes)"
