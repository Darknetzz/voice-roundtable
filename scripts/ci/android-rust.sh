#!/usr/bin/env bash
# What the engine inside the Android app is built with: Rust for arm64 phones, cargo-ndk and the NDK, whose
# version is the one in android/app/build.gradle.kts. The Rust parts are in $CARGO_HOME and $RUSTUP_HOME, which CI keeps.
set -euo pipefail
cd "$(dirname "$0")/../.."

CARGO_NDK=4.1.2
NDK=$(sed -n 's/^ *ndkVersion = "\(.*\)"$/\1/p' android/app/build.gradle.kts)
[[ -n "$NDK" ]] || { echo "No ndkVersion in android/app/build.gradle.kts" >&2; exit 1; }

# Build scripts are compiled for the machine itself.
command -v cc >/dev/null || { apt-get update -qq && apt-get install -y -qq --no-install-recommends gcc libc6-dev >/dev/null; }
command -v rustup >/dev/null ||
  curl -fsSL https://sh.rustup.rs | sh -s -- -y --no-modify-path --profile minimal --default-toolchain none
rustup toolchain install stable --profile minimal --target aarch64-linux-android
rustup default stable
[[ "$(cargo ndk --version 2>/dev/null)" == *" $CARGO_NDK" ]] ||
  CARGO_TARGET_DIR=$(mktemp -d) cargo install --locked --force "cargo-ndk@$CARGO_NDK"
(yes || true) | sdkmanager "ndk;$NDK" >/dev/null
