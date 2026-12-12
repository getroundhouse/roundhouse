#!/usr/bin/env bash
# Warms the Linux image that CI's RunsOn runners start from, with what each of ci.yml's jobs on them otherwise installs
# as it starts: the OS packages, and the Rust and Zig this commit pins. A job still installs whatever its
# runner lacks, so an image built from an older commit makes a job slower, not wrong.
#
#   tools/ci/warm-linux-image.sh
#
# .github/workflows/linux-image.yml runs it from a clone of main, as the user a job runs as, in a VM started from
# RunsOn's image. It installs into the system, the runner's tool cache and that user's home, so it refuses to run
# anywhere but a GitHub runner's image.
set -euo pipefail
cd "$(dirname "$0")/../.."

# Where a runner keeps the tools its actions install, which is where the Zig action looks before it downloads.
tool_cache="${RUNNER_TOOL_CACHE:-/opt/hostedtoolcache}"
if [ "$(uname -s)" != Linux ] || [ "$(id -un)" != runner ] || [ ! -d "$tool_cache" ]; then
  echo "error: this installs packages, and tools into $tool_cache and \$HOME, so it runs only as runner in a GitHub" \
    "runner's Linux image" >&2
  exit 1
fi

zig_version="$(tools/ci/pinned-zig.sh version)"

LINUX_PACKAGES="$(tools/ci/linux-packages.sh)" .github/install-linux-packages.sh

# Rust, with the toolchain and components rust-toolchain.toml names. The image has rustup in the user's home, where a
# job's PATH finds it.
PATH="$HOME/.cargo/bin:$PATH" rustup toolchain install

# Zig, in the tool cache as the Zig action leaves it, under the names Node gives each architecture.
case "$(uname -m)" in
  aarch64) node_arch=arm64 ;;
  x86_64) node_arch=x64 ;;
  *) echo "error: no Zig for $(uname -m)" >&2 && exit 1 ;;
esac
zig_home="$tool_cache/zig/$zig_version/$node_arch"
if [ ! -e "$zig_home.complete" ]; then
  tools/ci/pinned-zig.sh install "$zig_home"
  touch "$zig_home.complete"
fi
