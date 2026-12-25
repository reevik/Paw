#!/bin/sh
# Build the two programs for Linux on this machine (static, no Docker needed).
#   ./build.sh [check]
set -eu
cd "$(dirname "$0")"
tools="${PAW_CLUSTER_HOME:-$HOME/.paw-cluster}/tools"
arch="${PAW_CLUSTER_ARCH:-$(uname -m | sed 's/arm64/aarch64/')}"
target="$arch-unknown-linux-musl"
export PATH="$tools/py/bin:$PATH" PYTHONPATH="$tools/py" CARGO_INCREMENTAL=0
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-${PAW_CLUSTER_HOME:-$HOME/.paw-cluster}/target}"
# Zig is the linker; both come from PyPI, into this folder only (about 430 MB).
[ -x "$tools/py/bin/cargo-zigbuild" ] ||
  python3 -m pip install --quiet --disable-pip-version-check --no-cache-dir --target "$tools/py" ziglang==0.17.1 cargo-zigbuild==0.25.1
if [ "${1:-}" = check ]; then
  exec cargo-zigbuild check --release --target "$target"
fi
cargo-zigbuild zigbuild --release --target "$target"
mkdir -p out
cp "$CARGO_TARGET_DIR/$target/release/paw-node" "$CARGO_TARGET_DIR/$target/release/paw-operator" out/
ls -lh out
