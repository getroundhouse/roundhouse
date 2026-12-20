#!/usr/bin/env bash
# Packages the binaries `tools/build.sh --package` built on Linux as Roundhouse's AppImage and update package, with
# Velopack's `vpk`, and separate hub and worker archives. The AppImage holds ONNX Runtime beside the app, from
# `tools/onnxruntime-fetch.sh`. Runs on Linux, and needs `curl`, `jq`, `unzip`, `readelf`, the .NET SDK for `vpk`
# and Ubuntu's `squashfs-tools`. It also makes an archive of each provider
# `tools/build.sh --providers` built, which needs only `jq` and `readelf`.
#
#   tools/package/package-linux.sh --prebuilt DIR              Package the binaries in DIR, built from this commit
#   tools/package/package-linux.sh --prebuilt DIR --arch arm64 The same, for binaries built for ARM64, not amd64
#   tools/package/package-linux.sh --prebuilt DIR --out DIR    Write to DIR rather than target/package-linux-ARCH
#   tools/package/package-linux.sh --providers DIR             Make the archive of each provider in DIR, with the
#                                                              binaries' package or without it, and copy DIR's
#                                                              providers.json beside `releases/`
#   tools/package/package-linux.sh --print-version             Print the version this commit packages as, and stop
#
# Writes `releases/`. The default directory's `releases/` starts empty. Another directory's keeps what's there, and a
# package from an earlier version gets a delta to this one.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=SCRIPTDIR/../build.sh
source "$HERE/../build.sh"
# shellcheck source=SCRIPTDIR/vpk.sh
source "$HERE/vpk.sh"
ICON="$ROOT/apps/desktop/icons/working.iconset/icon_256x256@2x.png"
# Ubuntu 22.04's, so the app runs there and on every distro since. The binaries can't be static, since GPUI loads the
# system's Vulkan driver, which is built against the system's glibc.
GLIBC=2.35

built_for() {
  case "$(readelf -h "$1" | sed -n 's/^ *Machine: *//p')" in
    "Advanced Micro Devices X86-64") echo amd64 ;;
    AArch64) echo arm64 ;;
    *) echo "something else" ;;
  esac
}

glibc_needed() {
  readelf -V --wide "$1" | grep -o 'GLIBC_[0-9][0-9.]*' | sed 's/^GLIBC_//' | sort -uV | tail -n 1
}

# Dies unless `file`, a program or a library, runs on ARCH with glibc GLIBC.
check_runs() {
  local file=$1 what=$2 for needs
  for="$(built_for "$file")"
  [ "$for" = "$ARCH" ] || die "$what is built for $for, not $ARCH"
  needs="$(glibc_needed "$file")"
  [ "$(printf '%s\n' "$needs" "$GLIBC" | sort -V | tail -n 1)" = "$GLIBC" ] \
    || die "$what needs glibc $needs, and may need no newer than $GLIBC, Ubuntu 22.04's"
}

# Copies a program the build made into `to`, once it's this build and runs where the release does.
stage_program() {
  local prebuilt=$1 bin=$2 to=$3
  [ -f "$prebuilt/$bin" ] || die "$prebuilt has no $bin"
  grep -qaF "$BUILD" "$prebuilt/$bin" || die "$bin in $prebuilt isn't build $BUILD"
  check_runs "$prebuilt/$bin" "$bin in $prebuilt"
  cp "$prebuilt/$bin" "$to/$bin"
  # An artifact's download loses it.
  chmod 755 "$to/$bin"
}

stage() {
  local staging=$1 prebuilt=$2 bin
  mkdir "$staging/bins"
  for bin in "${BINARIES[@]}"; do
    stage_program "$prebuilt" "$bin" "$staging/bins"
  done
  stage_onnxruntime "$staging/bins" "$RUNTIME" libonnxruntime.so
  check_runs "$staging/bins/libonnxruntime.so" "ONNX Runtime for $RUNTIME"
}

# After the AppImage's runtime, a program whose section headers are the last of it.
files_start() {
  readelf -h "$1" | awk -F: '
    /Start of section headers/ { start = $2 + 0 }
    /Size of section headers/ { size = $2 + 0 }
    /Number of section headers/ { count = $2 + 0 }
    END { print start + size * count }'
}

# Checks vpk made what the release workflow publishes, under the names it publishes them by.
check() {
  local releases=$1 appimage=$PACK_ID-$CHANNEL.AppImage bin file full held start
  for file in "$appimage" "$FEED"; do
    [ -f "$releases/$file" ] || die "vpk didn't make $file. It made: $(cd "$releases" && echo *)"
  done
  full="$(full_package "$releases" "$FEED")"
  # Read whole before grep, which stops reading at the first match, so pipefail would count unzip's SIGPIPE.
  held="$(unzip -Z1 "$releases/$full")"
  grep -qx "lib/app/$PACK_ID.AppImage" <<< "$held" || die "$full doesn't hold the AppImage"
  start="$(files_start "$releases/$appimage")"
  held="$(unsquashfs -o "$start" -ll "$releases/$appimage")"
  for bin in "${BINARIES[@]}" UpdateNix; do
    grep -qE "^-rwxr-xr-x .* squashfs-root/usr/bin/$bin\$" <<< "$held" || die "$appimage doesn't hold $bin, executable"
  done
  for file in "${NOTICES[@]}"; do
    unsquashfs -o "$start" -cat "$releases/$appimage" "usr/bin/$file" | cmp "$HERE/$file" - \
      || die "$appimage is missing $file"
  done
  check_onnxruntime "$appimage" squashfs-root/usr/bin "$(unsquashfs -o "$start" -l "$releases/$appimage")"
}

package() {
  local out=$1 prebuilt=$2
  prepare_vpk
  command -v mksquashfs > /dev/null \
    || die "vpk makes the AppImage with mksquashfs, such as from \`apt install squashfs-tools\`"
  VERSION="$(version)"
  stamp no
  mkdir -p "$out/releases"
  check_newer "$out/releases" "$FEED"
  # Not local, because the trap outlives this function if anything fails.
  staging="$(mktemp -d)"
  trap 'rm -rf "$staging"' EXIT
  stage "$staging" "$prebuilt"
  stage_notice "$staging/bins"
  dotnet_here vpk '[linux]' --skip-updates pack --packId "$PACK_ID" --packVersion "$VERSION" --packTitle Roundhouse \
    --runtime "$RUNTIME" --channel "$CHANNEL" --packDir "$staging/bins" --mainExe roundhouse-desktop \
    --icon "$ICON" --categories Development --outputDir "$out/releases"
  check "$out/releases"
  hub_archive "$staging/bins" "$out/releases/$(hub_archive_name "$CHANNEL")"
  worker_archive "$staging/bins" "$staging" "$out/releases/$(worker_archive_name "$CHANNEL")"
  echo "Packaged $VERSION for Linux on $ARCH, build $BUILD:"
  echo "  $out/releases/$PACK_ID-$CHANNEL.AppImage"
  echo "  $out/releases/$(hub_archive_name "$CHANNEL")"
  echo "  $out/releases/$(worker_archive_name "$CHANNEL")"
}

# The archive of each provider in `built`, once it's this build and runs where the release does.
package_providers() {
  local out=$1 built=$2 name names
  VERSION="$(version)"
  stamp no
  mkdir -p "$out/releases"
  # Not local, as `package`'s isn't, whose staging this leaves to the trap too.
  provider_staging="$(mktemp -d)"
  trap 'rm -rf "${staging:-}" "$provider_staging"' EXIT
  names="$(built_providers "$built")"
  echo "Packaged $VERSION's providers for Linux on $ARCH, build $BUILD:"
  for name in $names; do
    stage_program "$built" "roundhouse-$name" "$provider_staging"
    program_archive "$provider_staging/roundhouse-$name" "$out/releases/$(provider_archive_name "$CHANNEL" "$name")"
    echo "  $out/releases/$(provider_archive_name "$CHANNEL" "$name")"
  done
  # What the providers said of themselves, which `roundhouse-publish` lists them by, beside their archives.
  cp "$built/providers.json" "$out/providers.json"
}

out="" prebuilt="" providers="" ARCH=amd64
while [ $# -gt 0 ]; do
  case "$1" in
    --arch) ARCH="${2:?--arch needs amd64 or arm64}"; shift ;;
    --out) out="${2:?--out needs a directory}"; shift ;;
    --prebuilt) prebuilt="$(cd "${2:?--prebuilt needs a directory}" && pwd)"; shift ;;
    --providers) providers="$(cd "${2:?--providers needs a directory}" && pwd)"; shift ;;
    --print-version) version; exit ;;
    *) die "unknown option $1. See the top of this script" ;;
  esac
  shift
done
# `roundhouse-publish` knows the feed and the downloads by the channel. Each names its processor, since vpk leaves its
# default channel, `linux`, out of the AppImage's name.
case "$ARCH" in
  amd64) CHANNEL=linux-amd64 RUNTIME=linux-x64 ;;
  arm64) CHANNEL=linux-arm64 RUNTIME=linux-arm64 ;;
  *) die "--arch is amd64 or arm64, not $ARCH" ;;
esac
FEED="releases.$CHANNEL.json"
[ -n "$prebuilt$providers" ] || die "--prebuilt DIR is needed, with the binaries \`tools/build.sh --package DIR\` built \
on Linux, or --providers DIR, with the providers \`tools/build.sh --providers DIR\` built"
if [ -z "$out" ]; then
  out="$(target_dir)/package-linux-$ARCH"
  rm -rf "$out/releases"
fi
mkdir -p "$out"
out="$(cd "$out" && pwd)"
[ -z "$prebuilt" ] || package "$out" "$prebuilt"
[ -z "$providers" ] || package_providers "$out" "$providers"
