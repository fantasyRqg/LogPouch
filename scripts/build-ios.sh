#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

# Build static libs for device + simulator archs.
cargo build -p logpouch-ffi --release --target aarch64-apple-ios
cargo build -p logpouch-ffi --release --target aarch64-apple-ios-sim

LIB=liblogpouch_ffi.a
mkdir -p ios/Binary build/ios/headers

# Generate Swift bindings + the C header/modulemap UniFFI emits.
./scripts/generate-bindings.sh

# UniFFI emits logpouch_ffiFFI.h and logpouch_ffiFFI.modulemap into bindings/swift/.
# xcodebuild's -headers dir for a static-lib xcframework needs the header(s) plus a
# modulemap named exactly "module.modulemap". The modulemap references the header by
# relative path, so both must live in the same headers dir.
cp bindings/swift/logpouch_ffiFFI.h build/ios/headers/
cp bindings/swift/logpouch_ffiFFI.modulemap build/ios/headers/module.modulemap

rm -rf ios/Binary/LogPouchCore.xcframework
xcodebuild -create-xcframework \
  -library "target/aarch64-apple-ios/release/$LIB" -headers build/ios/headers \
  -library "target/aarch64-apple-ios-sim/release/$LIB" -headers build/ios/headers \
  -output ios/Binary/LogPouchCore.xcframework

echo "Built ios/Binary/LogPouchCore.xcframework"
