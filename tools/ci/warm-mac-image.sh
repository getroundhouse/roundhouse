#!/usr/bin/env bash
# Warms the macOS image that CI's self-hosted Mac runners start from. It installs the Rust, Zig and nextest
# this commit pins, and builds the tests, the programs they run and Clippy's checks in WORKDIR. A job's checkout then
# rewrites only the files its commit changed, so cargo rebuilds only the crates those touch, and a commit that changes
# no Rust builds nothing. That needs actions/checkout's `clean: false`, since its default cleans target/ away.
#
#   tools/ci/warm-mac-image.sh WORKDIR
#
# WORKDIR is a clone of main where the runner checks a job's commit out, `_work/roundhouse/roundhouse` in the runner's
# folder. The image builder clones it and runs this script from that clone, in a VM with Xcode and its Metal toolchain
# installed. The script installs into the user's home, so it refuses to run outside a GitHub runner's image.
set -euo pipefail

if [ $# -ne 1 ]; then
  echo "usage: $0 WORKDIR" >&2
  exit 2
fi
dir="$(cd "$1" && pwd)"
if [ "$(uname -s)" != Darwin ] || [ ! -d "$HOME/actions-runner" ]; then
  echo "error: this installs Rust, Zig and nextest into \$HOME, so it runs only in a Mac image with GitHub's runner in ~/actions-runner" >&2
  exit 1
fi
# gpui-pre-apple's build script compiles its Metal shaders with xcrun.
if ! xcrun --find metal >/dev/null; then
  echo "error: Xcode's Metal toolchain isn't installed: xcodebuild -downloadComponent MetalToolchain" >&2
  exit 1
fi

# actions/checkout deletes a checkout whose remote isn't exactly the URL it fetches from, which has no `.git`, and
# clones again, so every file would be new to cargo.
git -C "$dir" remote set-url origin https://github.com/getroundhouse/roundhouse

# The versions CI pins, read from where Renovate raises them.
pinned() {
  local value
  value="$(sed -n "s/^ *$1: *\([0-9][0-9.]*\)\$/\1/p" "$dir/$2")"
  if [ "$(printf '%s\n' "$value" | grep -c .)" -ne 1 ]; then
    echo "error: $2 doesn't pin $1 once" >&2
    exit 1
  fi
  echo "$value"
}
zig_version="$(pinned version .github/actions/zig/action.yml)"
nextest_version="$(pinned NEXTEST_VERSION .github/workflows/ci.yml)"

# The job puts these first on its PATH too, in this order.
mkdir -p "$HOME/.cargo/bin" "$HOME/.local/bin"
export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"

# Rust, with the toolchain and components rust-toolchain.toml names.
if ! command -v rustup >/dev/null; then
  curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs |
    sh -s -- -y --no-modify-path --profile minimal --default-toolchain none
fi
(cd "$dir" && rustup toolchain install)

# Zig, which builds Ghostty's terminal core. The checksum comes from ziglang.org's index of the same releases, so it
# catches a broken download rather than a forged one.
if [ "$(zig version 2>/dev/null)" != "$zig_version" ]; then
  release="$(curl -fsSL https://ziglang.org/download/index.json | jq -c --arg v "$zig_version" '.[$v]["aarch64-macos"]')"
  if [ "$release" = null ]; then
    echo "error: ziglang.org lists no Zig $zig_version for aarch64-macos" >&2
    exit 1
  fi
  tarball="$(mktemp)"
  curl -fsSL -o "$tarball" "$(jq -r .tarball <<<"$release")"
  echo "$(jq -r .shasum <<<"$release")  $tarball" | shasum -a 256 -c - >/dev/null
  zig_home="$HOME/.local/share/zig/$zig_version"
  rm -rf "$zig_home" && mkdir -p "$zig_home"
  tar -xJf "$tarball" -C "$zig_home" --strip-components 1
  rm "$tarball"
  ln -sf "$zig_home/zig" "$HOME/.local/bin/zig"
fi

# nextest, as nextest's own install instructions fetch it.
if ! grep -q "^cargo-nextest $nextest_version " <<<"$(cargo nextest --version 2>/dev/null)"; then
  curl -fsSL "https://get.nexte.st/$nextest_version/mac" | tar -xzf - -C "$HOME/.cargo/bin"
fi

# What ci.yml's macos job builds, with its own commands and environment, since a build with any other options leaves
# what the job builds unbuilt. GitHub's runner sets CI, which turns cargo's incremental compilation off, and the job
# turns it back on: a small change rebuilds in half the time with it, and its cache can't grow, since every VM starts
# from here.
export CI=true CARGO_INCREMENTAL=1
cd "$dir"
cargo nextest run --profile mac --workspace --locked --no-run
cargo build --workspace --examples --bin mac-tests --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
