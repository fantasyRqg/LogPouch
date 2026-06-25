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

echo "Built native libs → $OUT/<abi>/liblogpouch_ffi.so"
