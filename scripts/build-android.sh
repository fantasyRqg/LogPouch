#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

: "${ANDROID_NDK_HOME:?Set ANDROID_NDK_HOME to your Android NDK path}"

OUT=android/src/main/jniLibs
mkdir -p "$OUT"

# cargo-ndk maps Android ABIs to Rust targets and links against the NDK.
cargo ndk \
  -t arm64-v8a \
  -t x86_64 \
  -t armeabi-v7a \
  -o "$OUT" \
  build -p logpouch-ffi --release

# Regenerate Kotlin bindings (committed) from a built library.
cargo build -p logpouch-ffi --release
LIB="target/release/liblogpouch_ffi.dylib"; [ -f "$LIB" ] || LIB="target/release/liblogpouch_ffi.so"
[ -f "$LIB" ] || { echo "native lib not found: $LIB" >&2; exit 1; }
cargo run -p logpouch-ffi --bin uniffi-bindgen -- generate --library "$LIB" --language kotlin --out-dir build/kotlin-bindings
mkdir -p android/src/main/java/uniffi/logpouch_ffi
cp build/kotlin-bindings/uniffi/logpouch_ffi/logpouch_ffi.kt android/src/main/java/uniffi/logpouch_ffi/logpouch_ffi.kt

echo "Built jniLibs (arm64-v8a, x86_64, armeabi-v7a) → $OUT/<abi>/liblogpouch_ffi.so + regenerated Kotlin bindings"
