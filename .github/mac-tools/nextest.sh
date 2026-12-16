#!/usr/bin/env bash
# Keep nextest beside Cargo on the Studio's sticky disk.
set -euo pipefail

if ! grep -q "^cargo-nextest $NEXTEST_VERSION " <<<"$(cargo nextest --version 2>/dev/null)"; then
  curl -fsSL --retry 3 "https://get.nexte.st/$NEXTEST_VERSION/mac" | tar -xzf - -C "${CARGO_HOME:-$HOME/.cargo}/bin"
fi
