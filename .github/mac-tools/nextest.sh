#!/usr/bin/env bash
# Install beside Cargo so the sticky disk keeps nextest between runs.
set -euo pipefail

if ! grep -q "^cargo-nextest $NEXTEST_VERSION " <<<"$(cargo nextest --version 2>/dev/null)"; then
  curl -fsSL --retry 3 "https://get.nexte.st/$NEXTEST_VERSION/mac" | tar -xzf - -C "${CARGO_HOME:-$HOME/.cargo}/bin"
fi
