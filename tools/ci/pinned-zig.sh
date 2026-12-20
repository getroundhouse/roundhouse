#!/usr/bin/env bash
# Print CI's pinned Zig version or unpack that release for the host.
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
    arch="$(uname -m)"
    case "$(uname -s)" in
      Darwin)
        target="${arch/arm64/aarch64}-macos"
        checksum=(shasum -a 256)
        ;;
      Linux)
        target="$arch-linux"
        checksum=(sha256sum)
        ;;
      *) echo "error: unsupported Zig host $(uname -sm)" >&2; exit 1 ;;
    esac
    # The checksum comes from ziglang.org's index of the same releases, so it catches a broken download rather than a
    # forged one.
    release="$(curl -fsSL --retry 3 https://ziglang.org/download/index.json |
      jq -c --arg v "$version" --arg target "$target" '.[$v][$target]')"
    if [ "$release" = null ]; then
      echo "error: ziglang.org lists no Zig $version for $target" >&2
      exit 1
    fi
    tarball="$(mktemp)"
    trap 'rm -f "$tarball"' EXIT
    curl -fsSL --retry 3 -o "$tarball" "$(jq -r .tarball <<<"$release")"
    echo "$(jq -r .shasum <<<"$release")  $tarball" | "${checksum[@]}" -c - >/dev/null
    rm -rf "$home" && mkdir -p "$home"
    tar -xJf "$tarball" -C "$home" --strip-components 1
    ;;
  *)
    echo "usage: $0 version | install <directory>" >&2
    exit 2
    ;;
esac
