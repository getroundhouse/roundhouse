#!/bin/bash
# Zig as the C compiler for build.sh. Cargo's build scripts pass Rust's name for the target, which Zig doesn't know.
set -euo pipefail

args=()
for arg in "$@"; do
  [[ "$arg" == --target=* ]] || args+=("$arg")
done
# Without the checks Zig adds, which need a library to link with.
exec zig cc -target aarch64-linux-musl -fno-sanitize=undefined "${args[@]}"
