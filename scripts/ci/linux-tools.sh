#!/usr/bin/env bash
# What the app is built with on Linux, on a Debian or Ubuntu image: the libraries of the window, sound and Vulkan,
# LLVM for bindgen, and Rust, which is in $CARGO_HOME and $RUSTUP_HOME, which CI keeps.
set -euo pipefail

export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends build-essential ca-certificates clang cmake curl fontconfig git glslc \
  libasound2-dev libclang-dev libgtk-3-dev librsvg2-dev libssl-dev libvulkan-dev libwebkit2gtk-4.1-dev libxdo-dev \
  ninja-build pkg-config spirv-headers >/dev/null
command -v rustup >/dev/null ||
  curl -fsSL https://sh.rustup.rs | sh -s -- -y --no-modify-path --profile minimal --default-toolchain none
rustup toolchain install stable --profile minimal --component clippy
rustup default stable
# The checkout belongs to another user than the one in the container.
git config --global --add safe.directory "${CI_PROJECT_DIR:-$PWD}"
