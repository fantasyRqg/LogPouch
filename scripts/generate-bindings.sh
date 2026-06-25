#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

# Build the library so the bindgen can read its metadata.
cargo build -p logpouch-ffi --release

LIB="target/release/liblogpouch_ffi.dylib"
[ -f "$LIB" ] || LIB="target/release/liblogpouch_ffi.so"
[ -f "$LIB" ] || { echo "native lib not found: $LIB" >&2; exit 1; }

mkdir -p bindings/swift bindings/kotlin

# Proc-macro mode: generate from the built library (no .udl).
cargo run -p logpouch-ffi --bin uniffi-bindgen -- \
  generate --library "$LIB" --language swift --out-dir bindings/swift

cargo run -p logpouch-ffi --bin uniffi-bindgen -- \
  generate --library "$LIB" --language kotlin --out-dir bindings/kotlin

echo "Generated Swift bindings → bindings/swift/"
echo "Generated Kotlin bindings → bindings/kotlin/"
