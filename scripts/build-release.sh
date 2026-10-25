#!/usr/bin/env bash
# Reproducible release build: strips build-machine paths (home directory, cargo registry,
# checkout path) from the binary so panic messages and debug strings carry no local identifiers.
set -euo pipefail
cd "$(dirname "$0")/.."
CARGO_HOME_DIR="${CARGO_HOME:-$HOME/.cargo}"
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$PWD=/fibermap --remap-path-prefix=$CARGO_HOME_DIR=/cargo --remap-path-prefix=$HOME=/home"
cargo build --release --locked "$@"
BIN=target/release/fibermap; [ -f "$BIN.exe" ] && BIN="$BIN.exe"
if command -v strings >/dev/null && strings "$BIN" | grep -q "$HOME"; then
  echo "build-machine path leaked into $BIN" >&2; exit 1
fi
echo "built $BIN"
