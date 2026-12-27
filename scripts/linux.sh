#!/usr/bin/env bash
# cargo on Linux: the same, with Linux' folders in place of the Windows ones in .cargo/config.toml.
# What it needs installed is in README.md, "On Linux".
#
#   scripts/linux.sh build --release
#   scripts/linux.sh run --release
set -euo pipefail
cd "$(dirname "$0")/.."

export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$PWD/target}
export VULKAN_SDK=${VULKAN_SDK:-/usr}
if [[ -z "${LIBCLANG_PATH:-}" ]]; then
  # The newest LLVM there is, where Debian and Ubuntu put it, else the common folder.
  found=$(find /usr/lib/llvm-*/lib /usr/lib64 /usr/lib -maxdepth 1 -name 'libclang*.so*' 2>/dev/null | sort -rV | head -n 1 || true)
  [[ -n "$found" ]] || { echo "libclang was not found: install it, or set LIBCLANG_PATH to its folder" >&2; exit 1; }
  LIBCLANG_PATH=$(dirname "$found")
  export LIBCLANG_PATH
fi
exec cargo "$@"
