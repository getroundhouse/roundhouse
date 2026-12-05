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

# The versions CI pins, read from where Renovate raises them.
pinned() {
  local value
  value="$(sed -n "s/^ *$1: *\([0-9][0-9.]*\)\$/\1/p" "$2")"
  if [ "$(printf '%s\n' "$value" | grep -c .)" -ne 1 ]; then
    echo "error: $2 doesn't pin $1 once" >&2
    exit 1
  fi
  echo "$value"
}
zig_version="$(pinned version .github/actions/zig/action.yml)"

# The packages ci.yml gives its jobs: the lines folded under LINUX_PACKAGES, up to the next comment or key.
packages="$(awk '
  /^  LINUX_PACKAGES: >-$/ { listed = 1; next }
  listed && /^    [^# ]/ { printf "%s ", $0; next }
  listed { exit }
' .github/workflows/ci.yml)"
if [ -z "${packages// /}" ]; then
  echo "error: .github/workflows/ci.yml lists no LINUX_PACKAGES" >&2
  exit 1
fi
LINUX_PACKAGES="$packages" .github/install-linux-packages.sh

# Rust, with the toolchain and components rust-toolchain.toml names. The image has rustup in the user's home, where a
# job's PATH finds it.
PATH="$HOME/.cargo/bin:$PATH" rustup toolchain install

# Zig, in the tool cache as the Zig action leaves it, under the names Node gives each architecture. The checksum comes
# from ziglang.org's index of the same releases, so it catches a broken download rather than a forged one.
case "$(uname -m)" in
  aarch64) node_arch=arm64 ;;
  x86_64) node_arch=x64 ;;
  *) echo "error: no Zig for $(uname -m)" >&2 && exit 1 ;;
esac
zig_home="$tool_cache/zig/$zig_version/$node_arch"
if [ ! -e "$zig_home.complete" ]; then
  release="$(curl -fsSL https://ziglang.org/download/index.json |
    jq -c --arg v "$zig_version" --arg target "$(uname -m)-linux" '.[$v][$target]')"
  if [ "$release" = null ]; then
    echo "error: ziglang.org lists no Zig $zig_version for $(uname -m)-linux" >&2
    exit 1
  fi
  tarball="$(mktemp)"
  curl -fsSL -o "$tarball" "$(jq -r .tarball <<<"$release")"
  echo "$(jq -r .shasum <<<"$release")  $tarball" | sha256sum -c - >/dev/null
  rm -rf "$zig_home" && mkdir -p "$zig_home"
  tar -xJf "$tarball" -C "$zig_home" --strip-components 1
  rm "$tarball"
  touch "$zig_home.complete"
fi
