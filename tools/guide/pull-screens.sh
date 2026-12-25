#!/usr/bin/env bash
# Run in CI after checkout has left the screens as LFS pointers.
set -euo pipefail

screens=$(cargo run --locked -p guide -- --lfs-include)
# An empty --include would download every screen.
if [[ -n "$screens" ]]; then
  # Without the filters, git lfs pull can download the files and leave their pointers in place.
  git lfs install --local --skip-repo
  git lfs pull --include="$screens"
fi
