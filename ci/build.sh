#!/bin/bash
# Builds out/hm-unsigned.ipa on a Mac. Until ios/build.sh exists, only builds the engine's library (which fills the cache).
set -euo pipefail
cd "$(dirname "$0")/.."
export IPHONEOS_DEPLOYMENT_TARGET=17.0
rustup target add aarch64-apple-ios
if [ -x ios/build.sh ]; then exec ios/build.sh; fi
cd engine/src/OpenGMK
rustup target add aarch64-apple-ios
time cargo build --release --target aarch64-apple-ios -p gm8emulator --lib --keep-going || echo "engine not ready for iOS yet; dependencies are cached"
