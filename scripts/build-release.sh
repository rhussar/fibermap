#!/usr/bin/env bash
# Reproducible release build: strips build-machine paths (home directory, cargo registry,
# checkout path) from the binary so panic messages and debug strings carry no local identifiers.
set -euo pipefail
cd "$(dirname "$0")/.."
CARGO_HOME_DIR="${CARGO_HOME:-$HOME/.cargo}"
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$PWD=/fibermap --remap-path-prefix=$CARGO_HOME_DIR=/cargo --remap-path-prefix=$HOME=/home"
cargo build --release --locked "$@"
BIN=target/release/fibermap; [ -f "$BIN.exe" ] && BIN="$BIN.exe"
# `strings` is not on Windows runners; the check runs wherever it exists (macOS, Linux, Git Bash with binutils).
if command -v strings >/dev/null && strings "$BIN" | grep -q "$HOME"; then
  echo "build-machine path leaked into $BIN" >&2; exit 1
fi
# Ship the offline basemap packs next to the binary (what the installer and the DMG/MSI steps pick up).
mkdir -p target/release/basemap
if ls assets/basemap/*.fmbasemap >/dev/null 2>&1; then
  for f in assets/basemap/*.fmbasemap; do
    dst="target/release/basemap/$(basename "$f")"
    # Skip when target/release/basemap is a symlink to assets/basemap (same file).
    [ "$f" -ef "$dst" ] || cp "$f" "$dst"
  done
  echo "basemap packs: $(ls assets/basemap/*.fmbasemap | wc -l | tr -d ' ') available in target/release/basemap"
else
  echo "warning: no basemap packs in assets/basemap (run scripts/fetch_basemap_sources.sh && scripts/build_basemap.py); the app will draw a plain background" >&2
fi
# The installer ships the license next to the exe.
cp LICENSE target/release/LICENSE.txt
echo "built $BIN"
