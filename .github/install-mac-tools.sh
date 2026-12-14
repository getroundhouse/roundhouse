#!/usr/bin/env bash
# Installs Rust and Zig for builds on the self-hosted Mac. CI also pins nextest for its tests.
# Everything lands under $RUSTUP_HOME, $CARGO_HOME, ~/.local/share/zig and ~/.local/bin, which homelab-ci-action maps
# onto the sticky disk, so warm runs skip every download.
set -euo pipefail

cargo_bin="${CARGO_HOME:-$HOME/.cargo}/bin"
local_bin="$HOME/.local/bin"
mkdir -p "$cargo_bin" "$local_bin"
export PATH="$cargo_bin:$local_bin:$PATH"

# Rust, with the toolchain and components rust-toolchain.toml names.
if [ ! -x "$cargo_bin/rustup" ]; then
  curl --proto '=https' --tlsv1.2 -fsSL --retry 3 https://sh.rustup.rs |
    sh -s -- -y --no-modify-path --profile minimal --default-toolchain none
fi
rustup toolchain install --no-self-update

# Zig, which builds Ghostty's terminal core. The checksum comes from ziglang.org's index of the same releases, so it
# catches a broken download rather than a forged one.
zig_version="$(tools/ci/pinned-zig.sh version)"
if [ "$(zig version 2>/dev/null)" != "$zig_version" ]; then
  release="$(curl -fsSL --retry 3 https://ziglang.org/download/index.json | jq -c --arg v "$zig_version" '.[$v]["aarch64-macos"]')"
  if [ "$release" = null ]; then
    echo "error: ziglang.org lists no Zig $zig_version for aarch64-macos" >&2
    exit 1
  fi
  tarball="$(mktemp)"
  trap 'rm -f "${tarball:-}"' EXIT
  curl -fsSL --retry 3 -o "$tarball" "$(jq -r .tarball <<<"$release")"
  echo "$(jq -r .shasum <<<"$release")  $tarball" | shasum -a 256 -c - >/dev/null
  zig_home="$HOME/.local/share/zig/$zig_version"
  rm -rf "$zig_home" && mkdir -p "$zig_home"
  tar -xJf "$tarball" -C "$zig_home" --strip-components 1
  rm -f "$tarball"
  ln -sf "$zig_home/zig" "$local_bin/zig"
  # Drop older Zig versions so Renovate bumps don't accumulate on the sticky disk.
  for old in "$HOME/.local/share/zig"/*; do
    [ "$old" = "$zig_home" ] || rm -rf "$old"
  done
fi

# nextest, installed into $CARGO_HOME/bin so it persists on the sticky disk.
if [ -n "${NEXTEST_VERSION:-}" ] &&
  ! grep -q "^cargo-nextest $NEXTEST_VERSION " <<<"$(cargo nextest --version 2>/dev/null)"; then
  curl -fsSL --retry 3 "https://get.nexte.st/$NEXTEST_VERSION/mac" | tar -xzf - -C "$cargo_bin"
fi
