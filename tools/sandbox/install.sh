#!/usr/bin/env bash
# Gives a workspace's sandbox what building this repository needs, which the stock Ubuntu it starts from lacks: the
# packages CI's Linux jobs install, the Rust and Zig this commit pins, and the tools agents and CI's scripts reach for.
#
#   tools/sandbox/install.sh
#
# .roundhouse/settings.toml runs it as the setup script of a workspace on microsandbox, as the sandbox's user, who can
# sudo. Safe to run again, when it installs only what's missing.
set -euo pipefail
cd "$(dirname "$0")/../.."

# What a GitHub runner's image has already, so ci.yml doesn't list it: a C compiler and make for build scripts, jq and
# python3 for CI's scripts and this one, gh for pull requests, and Git LFS, which the worker's tests run.
packages="$(tools/ci/linux-packages.sh) build-essential jq python3 gh git-lfs"
# Without a terminal, so a package that would ask a question, such as tzdata, takes its default.
sudo env DEBIAN_FRONTEND=noninteractive apt-get update -qq
# shellcheck disable=SC2086 # Each package is a word.
sudo env DEBIAN_FRONTEND=noninteractive apt-get install -y -qq $packages

# Rust, with the toolchain and components rust-toolchain.toml names.
if [ ! -x "$HOME/.cargo/bin/rustup" ]; then
  curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs | sh -s -- -y --no-modify-path --default-toolchain none
fi
"$HOME/.cargo/bin/rustup" toolchain install

# Zig, which builds Ghostty's terminal core.
zig_home="$HOME/.local/share/zig"
if [ "$("$zig_home/zig" version 2>/dev/null)" != "$(tools/ci/pinned-zig.sh version)" ]; then
  tools/ci/pinned-zig.sh install "$zig_home"
fi

# Where everything a sandbox's worker runs finds them: its PATH has ~/.local/bin, and not ~/.cargo/bin.
mkdir -p "$HOME/.local/bin"
ln -sf "$HOME"/.cargo/bin/* "$zig_home/zig" "$HOME/.local/bin/"

# The spec's screens, which the galleries compare against and a clone made without Git LFS holds only pointers to.
# Last, so a failure to fetch them leaves everything above in place.
git lfs install
git lfs pull
