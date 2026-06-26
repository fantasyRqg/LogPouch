#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

# 1. Build static libs for iOS device + simulator.
cargo build -p logpouch-ffi --release --target aarch64-apple-ios
cargo build -p logpouch-ffi --release --target aarch64-apple-ios-sim

# 2. Generate Swift bindings + the C header/modulemap from the built dylib.
./scripts/generate-bindings.sh

# 3. Place the generated Swift into the package sources (committed).
mkdir -p ios/Sources/LogPouch/Generated
cp bindings/swift/logpouch_ffi.swift ios/Sources/LogPouch/Generated/logpouch_ffi.swift

# 4. Assemble the headers dir the xcframework needs (header + module.modulemap).
# Nest both under a module-named subdir: Xcode copies every static-lib
# xcframework's headers into one shared $BUILT_PRODUCTS_DIR/include, so a
# top-level module.modulemap collides ("Multiple commands produce
# include/module.modulemap") with any OTHER UniFFI static-lib SDK in the same
# app. The subdir keeps our modulemap at include/logpouch_ffiFFI/module.modulemap.
rm -rf build/ios/headers && mkdir -p build/ios/headers/logpouch_ffiFFI
cp bindings/swift/logpouch_ffiFFI.h build/ios/headers/logpouch_ffiFFI/
cp bindings/swift/logpouch_ffiFFI.modulemap build/ios/headers/logpouch_ffiFFI/module.modulemap

# 5. Assemble the xcframework (device + simulator).
rm -rf ios/Binary/LogPouchCore.xcframework
mkdir -p ios/Binary
xcodebuild -create-xcframework \
  -library target/aarch64-apple-ios/release/liblogpouch_ffi.a -headers build/ios/headers \
  -library target/aarch64-apple-ios-sim/release/liblogpouch_ffi.a -headers build/ios/headers \
  -output ios/Binary/LogPouchCore.xcframework

echo "Built ios/Binary/LogPouchCore.xcframework and refreshed Generated/logpouch_ffi.swift"
