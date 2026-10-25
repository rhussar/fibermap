#!/usr/bin/env bash
# One-command verification for security reviewers. Run from the repository root on a clean
# checkout with Rust installed (https://rustup.rs). Every step prints what it checks.
set -euo pipefail
cd "$(dirname "$0")/.."

step() { printf '\n== %s ==\n' "$1"; }

step "1. Toolchain"
cargo --version; rustc --version

step "2. Dependency policy (cargo deny): licenses, advisories, banned networking crates"
cargo install cargo-deny cargo-audit cargo-cyclonedx --locked --quiet 2>/dev/null || true
cargo deny check

step "3. Known vulnerabilities (cargo audit, RustSec database)"
cargo audit

step "4. Dependency inventory for the shipping targets (no networking crates expected)"
for target in x86_64-pc-windows-msvc aarch64-apple-darwin; do
  echo "-- $target --"
  cargo tree -e normal --target "$target" --prefix none | sed 's/ (.*//' | sort -u > "deps-$target.txt"
  wc -l < "deps-$target.txt" | xargs printf "%s crates\n"
  if grep -iE '^(reqwest|hyper|ureq|curl|tokio|openssl|rustls|open|webbrowser|arboard)( |$)' "deps-$target.txt"; then
    echo "UNEXPECTED NETWORK/CLIPBOARD CRATE"; exit 1
  fi
done

step "5. Source checks: no unsafe code, no sockets, no process spawning, no telemetry"
grep -rn "forbid(unsafe_code)" src/lib.rs src/main.rs
! grep -rnE "std::net|TcpStream|UdpSocket|process::Command|reqwest|ureq" src

step "6. Tests, including hostile-input property tests"
cargo test --release --all-targets

step "7. SBOM (CycloneDX JSON)"
cargo cyclonedx --format json
ls -la *.cdx.json

step "8. Release build (paths remapped), checksum, and binary string checks"
scripts/build-release.sh
BIN=target/release/fibermap
[ -f "$BIN.exe" ] && BIN="$BIN.exe"
shasum -a 256 "$BIN" 2>/dev/null || sha256sum "$BIN"
echo "Dev-only harness compiled out:"; ! strings "$BIN" | grep -q FIBERMAP_ && echo "  ok (no FIBERMAP_* environment hooks)"
echo "No build-machine paths:"; ! strings "$BIN" | grep -q "$HOME" && echo "  ok"
echo "No URLs other than XML namespaces:"; strings "$BIN" | grep -oE "https?://[^ \"']+" | sort -u

step "Done"
