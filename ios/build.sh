#!/bin/bash
# Builds out/hm-unsigned.ipa on a Mac with Xcode: the engine as a static library, the app shell, an unsigned package.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
export IPHONEOS_DEPLOYMENT_TARGET=17.0
app=$root/out/Payload/HotlineMiami.app
rm -rf out
mkdir -p "$app" out/obj

# The shell first: it compiles in seconds, so its errors show up before the engine's build.
sdk=$(xcrun --sdk iphoneos --show-sdk-path)
xcrun --sdk iphoneos clang++ -target arm64-apple-ios$IPHONEOS_DEPLOYMENT_TARGET -isysroot "$sdk" \
    -std=c++20 -fobjc-arc -O2 -g -Wall -Wextra -Wno-unused-parameter -Wno-deprecated-declarations \
    -DGLES_SILENCE_DEPRECATION -c ios/shell.mm -o out/obj/shell.o

cd engine/src/OpenGMK
rustup target add aarch64-apple-ios
time cargo rustc --release --target aarch64-apple-ios -p gm8emulator --lib --crate-type staticlib
cd "$root"
lib=${CARGO_TARGET_DIR:-engine/src/OpenGMK/target}/aarch64-apple-ios/release/libgm8emulator.a

xcrun --sdk iphoneos clang++ -target arm64-apple-ios$IPHONEOS_DEPLOYMENT_TARGET -isysroot "$sdk" \
    out/obj/shell.o "$lib" -o "$app/HotlineMiami" -Wl,-dead_strip \
    -framework UIKit -framework Foundation -framework CoreFoundation -framework CoreGraphics -framework QuartzCore \
    -framework OpenGLES -framework AVFAudio -framework AudioToolbox -framework GameController \
    -framework CoreHaptics -framework Security -lc++

cp ios/icons/*.png "$app/"
plutil -convert binary1 -o "$app/Info.plist" ios/Info.plist
printf 'APPL????' > "$app/PkgInfo"
dsymutil "$app/HotlineMiami" -o out/HotlineMiami.dSYM
# Function names stay in, so that a backtrace in the game's log can be read.
strip -S "$app/HotlineMiami"
codesign --remove-signature "$app/HotlineMiami" 2>/dev/null || true
chmod 755 "$app/HotlineMiami"

file "$app/HotlineMiami"
xcrun vtool -show-build "$app/HotlineMiami"
otool -L "$app/HotlineMiami"
(cd out && zip -qry -9 hm-unsigned.ipa Payload)
ls -lh out/hm-unsigned.ipa
