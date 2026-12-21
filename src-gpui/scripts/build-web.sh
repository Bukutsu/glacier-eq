#!/usr/bin/env bash
# Build the GPUI web app (wasm32) into src-gpui/web-dist/.
#
# Output is a static directory: index.html, web-hid.js, the wasm-bindgen
# glue + module, and the icon assets gpui-kit's wasm asset source fetches
# on demand from {origin}/assets/icons/*.svg.
#
# Requires: cargo (with the wasm32-unknown-unknown target) and a
# wasm-bindgen CLI whose version matches Cargo.lock.
set -euo pipefail

cd "$(dirname "$0")/.."

if command -v rustup >/dev/null 2>&1; then
  rustup target add wasm32-unknown-unknown
fi

lock_version=$(grep -A1 '^name = "wasm-bindgen"$' ../Cargo.lock | grep -m1 version | cut -d'"' -f2)
bindgen=""
if command -v wasm-bindgen >/dev/null 2>&1; then
  bindgen=$(command -v wasm-bindgen)
fi
if [ -z "$bindgen" ]; then
  # A CLI downloaded by other tooling may be cached in ~/.cache/.wasm-pack.
  bindgen=$(find "$HOME/.cache/.wasm-pack" -name wasm-bindgen -type f 2>/dev/null | head -1 || true)
fi
if [ -z "$bindgen" ]; then
  echo "wasm-bindgen CLI not found. Install the version pinned in Cargo.lock:" >&2
  echo "  cargo install wasm-bindgen-cli --version $lock_version" >&2
  exit 1
fi
cli_version=$("$bindgen" --version | awk '{print $2}')
if [ "$cli_version" != "$lock_version" ]; then
  echo "wasm-bindgen CLI $cli_version does not match Cargo.lock ($lock_version)" >&2
  exit 1
fi

# The spike profile keeps release builds quick; drop these env overrides
# for a size-optimized artifact.
CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 \
  cargo build --release --locked --target wasm32-unknown-unknown --bin glacier-eq-gpui

rm -rf web-dist
mkdir -p web-dist/assets
cp web/index.html web/web-hid.js web-dist/
cp -r web/assets/icons web-dist/assets/icons
"$bindgen" ../target/wasm32-unknown-unknown/release/glacier-eq-gpui.wasm \
  --out-dir web-dist --target web --no-typescript

echo "Built src-gpui/web-dist/ (serve over HTTP; WebHID needs a secure context or localhost)."
