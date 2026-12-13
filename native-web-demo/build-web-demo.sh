#!/usr/bin/env bash
# Spike: builds the web demo (Traybay's real window in the browser) into
# native-web-demo/www/pkg. Serve native-web-demo/www with any static server;
# the page loads pkg/traybay_web_demo.js.
#
# Needs: rustup target add wasm32-unknown-unknown
#        cargo install wasm-bindgen-cli --version <the wasm-bindgen in Cargo.lock>
#        wasm-opt from binaryen (optional, about a third smaller)
set -euo pipefail
cd "$(dirname "$0")"

# Not stripped here: wasm-bindgen reads the wasm's feature section, and
# wasm-opt strips afterwards.
CARGO_PROFILE_RELEASE_STRIP=false \
  cargo build --release --locked --target wasm32-unknown-unknown

wasm-bindgen --target web --no-typescript \
  --out-dir www/pkg \
  target/wasm32-unknown-unknown/release/traybay_web_demo.wasm

if command -v wasm-opt >/dev/null; then
  wasm-opt -Oz --enable-bulk-memory --enable-nontrapping-float-to-int \
    --strip-debug --strip-producers \
    -o www/pkg/traybay_web_demo_bg.opt.wasm \
    www/pkg/traybay_web_demo_bg.wasm
  mv www/pkg/traybay_web_demo_bg.opt.wasm www/pkg/traybay_web_demo_bg.wasm
fi
ls -l www/pkg
