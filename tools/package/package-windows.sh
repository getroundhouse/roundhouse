#!/usr/bin/env bash
# Packages the binaries `tools/build.sh --package` built on Windows as Roundhouse's installer and update package, with
# Velopack's `vpk`, unsigned. They hold ONNX Runtime beside the app, from `tools/onnxruntime-fetch.sh`, and Setup
# installs Microsoft's Visual C++ runtime first wherever it's missing, as
# `docs/decisions/windows-installs-visual-cpp-runtime.md` says. Runs on a Mac or on Linux, and needs `curl`, `jq`,
# `unzip`, Python 3 and the .NET SDK for `vpk`.
#
#   tools/package/package-windows.sh --prebuilt DIR              Package the binaries in DIR, built from this commit
#   tools/package/package-windows.sh --prebuilt DIR --arch arm64 The same, for binaries built for ARM64, not amd64
#   tools/package/package-windows.sh --prebuilt DIR --out DIR    Write to DIR rather than target/package-windows-ARCH
#   tools/package/package-windows.sh --print-version             Print the version this commit packages as, and stop
#
# Writes `releases/`. The default directory's `releases/` starts empty. Another directory's keeps what's there, and a
# package from an earlier version gets a delta to this one.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=SCRIPTDIR/../build.sh
source "$HERE/../build.sh"
# shellcheck source=SCRIPTDIR/vpk.sh
source "$HERE/vpk.sh"
ICON="$ROOT/apps/desktop/icons/AppIcon.ico"

built_for() {
  python3 - "$1" << 'PYTHON'
import struct, sys

with open(sys.argv[1], "rb") as program:
    start = program.read(4096)
header = struct.unpack_from("<I", start, 0x3C)[0] if start[:2] == b"MZ" else 0
machine = struct.unpack_from("<H", start, header + 4)[0] if start[header:header + 4] == b"PE\0\0" else 0
print({0x8664: "amd64", 0xAA64: "arm64"}.get(machine, "something else"))
PYTHON
}

stage() {
  local staging=$1 prebuilt=$2 bin for
  mkdir "$staging/bins"
  for bin in "${BINARIES[@]}"; do
    [ -f "$prebuilt/$bin.exe" ] || die "$prebuilt has no $bin.exe"
    grep -qaF "$BUILD" "$prebuilt/$bin.exe" || die "$bin.exe in $prebuilt isn't build $BUILD"
    for="$(built_for "$prebuilt/$bin.exe")"
    [ "$for" = "$ARCH" ] || die "$bin.exe in $prebuilt is built for $for, not $ARCH"
    cp "$prebuilt/$bin.exe" "$staging/bins/$bin.exe"
  done
  stage_onnxruntime "$staging/bins" "$RUNTIME" onnxruntime.dll
  for="$(built_for "$staging/bins/onnxruntime.dll")"
  [ "$for" = "$ARCH" ] || die "ONNX Runtime for $RUNTIME is built for $for, not $ARCH"
}

# Checks vpk made what the release workflow publishes, under the names it publishes them by.
check() {
  local releases=$1 bin file full held app spec
  for file in "$PACK_ID-$CHANNEL-Setup.exe" "$PACK_ID-$CHANNEL-Portable.zip" "$FEED"; do
    [ -f "$releases/$file" ] || die "vpk didn't make $file. It made: $(cd "$releases" && echo *)"
  done
  full="$(full_package "$releases" "$FEED")"
  # Read whole before grep, which stops reading at the first match, so pipefail would count unzip's SIGPIPE.
  held="$(unzip -Z1 "$releases/$full")"
  app="$(grep -x '.*/roundhouse-desktop\.exe' <<< "$held")"
  for bin in "${BINARIES[@]}"; do
    grep -qxF "${app%/*}/$bin.exe" <<< "$held" || die "$full doesn't hold $bin.exe beside the app"
  done
  for file in "${NOTICES[@]}"; do
    unzip -p "$releases/$full" "${app%/*}/$file" | cmp "$HERE/$file" - || die "$full is missing $file"
  done
  check_onnxruntime "$full" "${app%/*}" "$held"
  # vpk writes the package's manifest beside the app, and Setup reads what to install first from it.
  spec="$(unzip -p "$releases/$full" "${app%/*}/sq.version")"
  grep -q "<runtimeDependencies>.*$VISUAL_CPP" <<< "$spec" || die "$full doesn't ask for $VISUAL_CPP"
}

package() {
  local out=$1 prebuilt=$2
  prepare_vpk
  VERSION="$(version)"
  stamp no
  mkdir -p "$out/releases"
  check_newer "$out/releases" "$FEED"
  # Not local, because the trap outlives this function if anything fails.
  staging="$(mktemp -d)"
  trap 'rm -rf "$staging"' EXIT
  stage "$staging" "$prebuilt"
  stage_notice "$staging/bins"
  # `[win]` has vpk package for Windows wherever it runs.
  dotnet_here vpk '[win]' --skip-updates pack --packId "$PACK_ID" --packVersion "$VERSION" --packTitle Roundhouse \
    --runtime "$RUNTIME" --channel "$CHANNEL" --packDir "$staging/bins" --mainExe roundhouse-desktop.exe \
    --framework "$VISUAL_CPP" --icon "$ICON" --outputDir "$out/releases"
  check "$out/releases"
  echo "Packaged $VERSION for Windows on $ARCH, build $BUILD:"
  echo "  $out/releases/$PACK_ID-$CHANNEL-Setup.exe"
}

out="" prebuilt="" ARCH=amd64
while [ $# -gt 0 ]; do
  case "$1" in
    --arch) ARCH="${2:?--arch needs amd64 or arm64}"; shift ;;
    --out) out="${2:?--out needs a directory}"; shift ;;
    --prebuilt) prebuilt="$(cd "${2:?--prebuilt needs a directory}" && pwd)"; shift ;;
    --print-version) version; exit ;;
    *) die "unknown option $1. See the top of this script" ;;
  esac
  shift
done
# `roundhouse-publish` knows the feed and the downloads by the channel.
case "$ARCH" in
  amd64) CHANNEL=win-amd64 RUNTIME=win-x64 VISUAL_CPP=vcredist143-x64 ;;
  arm64) CHANNEL=win-arm64 RUNTIME=win-arm64 VISUAL_CPP=vcredist143-arm64 ;;
  *) die "--arch is amd64 or arm64, not $ARCH" ;;
esac
FEED="releases.$CHANNEL.json"
[ -n "$prebuilt" ] || die "--prebuilt DIR is needed, with the binaries \`tools/build.sh --package DIR\` built on Windows"
if [ -z "$out" ]; then
  out="$(target_dir)/package-windows-$ARCH"
  rm -rf "$out/releases"
fi
mkdir -p "$out"
package "$(cd "$out" && pwd)" "$prebuilt"
