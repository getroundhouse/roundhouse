#!/usr/bin/env bash
# Install the toolchain and components named in rust-toolchain.toml on the Studio's sticky disk.
set -euo pipefail

cargo_bin="${CARGO_HOME:-$HOME/.cargo}/bin"
if [ ! -x "$cargo_bin/rustup" ]; then
  curl --proto '=https' --tlsv1.2 -fsSL --retry 3 https://sh.rustup.rs |
    sh -s -- -y --no-modify-path --profile minimal --default-toolchain none
fi
"$cargo_bin/rustup" toolchain install --no-self-update
echo "$cargo_bin" >> "$GITHUB_PATH"
