#!/usr/bin/env bash
# The rustup preset sets CARGO_HOME and RUSTUP_HOME when the disk mounts. Otherwise use the runner's home.
set -euo pipefail

arch=$(uname -m)
case "$(uname -s)-$arch" in
  Darwin-arm64) target=aarch64-apple-darwin; check=(shasum -a 256) ;;
  Linux-aarch64|Linux-x86_64) target="$arch-unknown-linux-gnu"; check=(sha256sum) ;;
  *) echo "error: no rustup pin for $(uname -sm)" >&2; exit 1 ;;
esac

# A version-only PR must fail even on a warm disk until the bot has pinned the new archives.
pins="$(dirname "$0")/rustup.json"
archive="$(jq -er .version "$pins")/$target/rustup-init"
sum=$(jq -er --arg archive "$archive" '.sha256[$archive] // error("missing rustup checksum for " + $archive)' "$pins")

cargo_bin="${CARGO_HOME:-$HOME/.cargo}/bin"
if [[ ! -x "$cargo_bin/rustup" ]]; then
  work=$(mktemp -d)
  trap 'rm -rf "$work"' EXIT
  init="$work/rustup-init"
  curl --proto '=https' --tlsv1.2 -fsSL --retry 3 -o "$init" \
    "https://static.rust-lang.org/rustup/archive/$archive"
  echo "$sum  $init" | "${check[@]}" -c -
  chmod +x "$init"
  "$init" -y -q --default-toolchain none --profile minimal --no-modify-path
fi
# The checkout's rust-toolchain.toml can change even when the disk already holds a toolchain.
"$cargo_bin/rustup" toolchain install --no-self-update
if [[ -n "${GITHUB_PATH:-}" ]]; then echo "$cargo_bin" >> "$GITHUB_PATH"; fi
