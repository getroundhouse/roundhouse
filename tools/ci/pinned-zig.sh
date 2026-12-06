#!/usr/bin/env bash
# The Zig CI pins, for whatever else builds on Linux: its version, or the release itself, unpacked into a directory.
#
#   tools/ci/pinned-zig.sh version
#   tools/ci/pinned-zig.sh install <directory>
set -euo pipefail
cd "$(dirname "$0")/../.."

# Read from where Renovate raises it.
action=.github/actions/zig/action.yml
version="$(sed -n 's/^ *version: *\([0-9][0-9.]*\)$/\1/p' "$action")"
if [ "$(printf '%s\n' "$version" | grep -c .)" -ne 1 ]; then
  echo "error: $action doesn't pin version once" >&2
  exit 1
fi

case "${1:-}" in
  version)
    echo "$version"
    ;;
  install)
    home="${2:?the directory to unpack Zig into}"
    # The checksum comes from ziglang.org's index of the same releases, so it catches a broken download rather than a
    # forged one.
    release="$(curl -fsSL https://ziglang.org/download/index.json |
      jq -c --arg v "$version" --arg target "$(uname -m)-linux" '.[$v][$target]')"
    if [ "$release" = null ]; then
      echo "error: ziglang.org lists no Zig $version for $(uname -m)-linux" >&2
      exit 1
    fi
    tarball="$(mktemp)"
    curl -fsSL -o "$tarball" "$(jq -r .tarball <<<"$release")"
    echo "$(jq -r .shasum <<<"$release")  $tarball" | sha256sum -c - >/dev/null
    rm -rf "$home" && mkdir -p "$home"
    tar -xJf "$tarball" -C "$home" --strip-components 1
    rm "$tarball"
    ;;
  *)
    echo "usage: $0 version | install <directory>" >&2
    exit 2
    ;;
esac
