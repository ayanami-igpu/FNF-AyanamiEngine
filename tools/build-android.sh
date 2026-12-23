#!/usr/bin/env bash
# Builds the Android APK.
#
# Requirements: Android SDK + NDK (ANDROID_HOME / ANDROID_NDK_HOME), a Rust
# toolchain with the android targets, `cargo install cargo-ndk`, and Gradle.
#
#   tools/build-android.sh <assets path | --no-assets> [--release]
set -euo pipefail
cd "$(dirname "$0")/.."

[ "$#" -ge 1 ] || { echo "usage: $0 <assets source> [--release]" >&2; exit 2; }
assets="$1"
profile=debug
cargo_flag=""
gradle_task=assembleDebug
if [ "${2:-}" = "--release" ]; then
    profile=release
    cargo_flag="--release"
    gradle_task=assembleRelease
fi

rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
if [ "$assets" = "--no-assets" ]; then
    # Small APK: the user copies the assets to /storage/emulated/0/Ayanami.
    rm -rf android/app/src/main/assets
    mkdir -p android/app/src/main/assets
else
    tools/prepare-assets.sh "$assets" android/app/src/main/assets
fi

# shellcheck disable=SC2086
cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 \
    -o android/app/src/main/jniLibs \
    build -p ayanami-app --lib $cargo_flag

(cd android && gradle "$gradle_task")
echo "APK: android/app/build/outputs/apk/$profile/"
