#!/usr/bin/env bash
# Packages this checkout as Roundhouse.app with Velopack's `vpk`: the portable zip, the update package and feed, and
# the hub's archive. Unsigned unless it's given an identity. macOS on Apple silicon only, and needs `jq` and the .NET
# SDK 8, 9 or 10, which runs `vpk`.
#
#   tools/package/package.sh                  Package this commit, unsigned
#   tools/package/package.sh --allow-dirty    The same, with uncommitted changes in the build
#   tools/package/package.sh --out DIR        Write to DIR rather than target/package
#   tools/package/package.sh --prebuilt DIR   Package the binaries in DIR, which `tools/build.sh --package` built
#                                             from this commit
#   tools/package/package.sh --print-version  Print the version this commit packages as, and stop
#   tools/package/package.sh --sign IDENTITY [--keychain PATH] [--notary-profile NAME]
#       Sign with a Developer ID, named as `codesign -s` takes it, or `-` for ad hoc, and given a notarytool profile,
#       notarize and staple, then check Gatekeeper takes it
#
# Writes `releases/` and `Roundhouse.app`, unzipped from the portable zip. The default directory's `releases/` starts
# empty. Another directory's keeps what's there, and a package from an earlier version gets a delta to this one.
#
# To try updating from a feed other than the published one, package with ROUNDHOUSE_UPDATE_URL and
# ROUNDHOUSE_UPDATE_KEY set, and publish to it with `publish.py`.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=SCRIPTDIR/../build.sh
source "$HERE/../build.sh"
# shellcheck source=SCRIPTDIR/vpk.sh
source "$HERE/vpk.sh"
ICONSET="$ROOT/apps/desktop/icons/working.iconset"
# `publish.py` knows the feed and the downloads by this name.
CHANNEL=macos-arm64

stage() {
  local staging=$1 prebuilt=$2 bin
  if [ -z "$prebuilt" ]; then
    build_release "$staging/bins"
  else
    mkdir "$staging/bins"
    for bin in "${BINARIES[@]}" "$NOW_PLAYING"; do
      cp "$prebuilt/$bin" "$staging/bins/$bin"
    done
  fi
  iconutil -c icns "$ICONSET" -o "$staging/AppIcon.icns"
  cp "$HERE/Info.plist" "$staging/Info.plist"
  plutil -replace CFBundleShortVersionString -string "$VERSION" "$staging/Info.plist"
  plutil -replace CFBundleVersion -string "$VERSION" "$staging/Info.plist"
  # vpk copies the icon into Resources under the name it's given.
  plutil -replace CFBundleIconFile -string AppIcon.icns "$staging/Info.plist"
}

# vpk changes the binaries when it signs them, so this checks the bundle it made.
check() {
  local app=$1 signed=$2 notarized=$3 bin key value file expected
  for key in CFBundleShortVersionString CFBundleVersion; do
    value="$(plutil -extract "$key" raw "$app/Contents/Info.plist")"
    [ "$value" = "$VERSION" ] || die "the bundle's $key is $value, not $VERSION"
  done
  for bin in "${BINARIES[@]}" "$NOW_PLAYING"; do
    value="$(lipo -archs "$app/Contents/MacOS/$bin")"
    [ "$value" = arm64 ] || die "$bin is built for $value, not arm64"
  done
  # The app has no --version, since it opens a window, so its build is looked for in the binary.
  for bin in roundhoused roundhouse; do
    value="$("$app/Contents/MacOS/$bin" --version)"
    [ "$value" = "$bin $BUILD" ] || die "$bin says it's \"$value\", not $BUILD"
  done
  grep -qaF "$BUILD" "$app/Contents/MacOS/roundhouse-desktop" || die "roundhouse-desktop doesn't hold its build, $BUILD"
  [ "$signed" = yes ] || return 0
  codesign --verify --deep --strict "$app"
  expected="$(plutil -convert json -o - "$HERE/Roundhouse.entitlements")"
  for file in "${BINARIES[@]/#/$app/Contents/MacOS/}" "$app/Contents/MacOS/UpdateMac"; do
    # Read whole before grep, which stops reading at the first match, so pipefail would count codesign's SIGPIPE.
    value="$(codesign -d --verbose=1 "$file" 2>&1)"
    grep -Eq '^CodeDirectory .*flags=0x[0-9a-f]+\([^)]*runtime' <<< "$value" \
      || die "$(basename "$file") isn't signed with the hardened runtime"
    value="$(codesign -d --entitlements - --xml "$file" 2> /dev/null | plutil -convert json -o - - 2> /dev/null || true)"
    [ "$value" = "$expected" ] || die "$(basename "$file") is signed with entitlements other than Roundhouse.entitlements"
  done
  # A library only the linker signed has no hardened runtime, and notarization would refuse it.
  value="$(codesign -d --verbose=1 "$app/Contents/MacOS/$NOW_PLAYING" 2>&1)"
  grep -Eq '^CodeDirectory .*flags=0x[0-9a-f]+\([^)]*runtime' <<< "$value" \
    || die "$NOW_PLAYING isn't signed with the rest of the bundle"
  [ "$notarized" = yes ] || return 0
  # The `origin=` line names whose certificate it is, so it's left out.
  value="$(spctl --assess --type execute -vv "$app" 2>&1)" \
    || die "Gatekeeper refuses the app: $(grep -v '^origin=' <<< "$value")"
  grep -qx 'source=Notarized Developer ID' <<< "$value" \
    || die "Gatekeeper doesn't take the app as notarized: $(grep -v '^origin=' <<< "$value")"
  xcrun stapler validate "$app" > /dev/null || die "the app has no notarization ticket stapled to it"
}

# Notarizing the app notarizes each binary in it, so each stays notarized out of the bundle.
check_hub() {
  local archive=$1 app=$2 signed=$3 notarized=$4 unpacked=$staging/hub bin
  mkdir "$unpacked"
  tar -xzf "$archive" -C "$unpacked"
  for bin in roundhoused roundhouse; do
    cmp -s "$unpacked/$bin" "$app/Contents/MacOS/$bin" || die "$bin in $(basename "$archive") isn't the bundle's"
    [ "$signed" = yes ] || continue
    codesign --verify --strict "$unpacked/$bin" || die "$bin out of the bundle isn't signed"
    [ "$notarized" = yes ] || continue
    codesign --verify --strict -R=notarized --check-notarization "$unpacked/$bin" \
      || die "$bin out of the bundle isn't notarized"
  done
}

package() {
  local allow_dirty=$1 out=$2 prebuilt=$3 sign=$4 keychain=$5 notary=$6 signing=() signed notarized hub
  refuse_vpk_variables
  dotnet_tools
  VERSION="$(version)"
  stamp "$allow_dirty" package
  mkdir -p "$out/releases"
  check_newer "$out/releases" "releases.$CHANNEL.json"
  # Not local, because the trap outlives this function if anything fails.
  staging="$(mktemp -d)"
  trap 'rm -rf "$staging"' EXIT
  stage "$staging" "$prebuilt"
  if [ -n "$sign" ]; then
    signing+=(--signAppIdentity "$sign")
    [ -z "$keychain" ] || signing+=(--keychain "$keychain")
    [ -z "$notary" ] || signing+=(--notaryProfile "$notary")
  fi
  # The portable zip and no installer. vpk's installer puts the app in /Applications as root, so every update would
  # then ask for an admin password. The entitlements go in even unsigned, so nothing else can choose them.
  dotnet_here vpk --skip-updates pack --packId "$PACK_ID" --packVersion "$VERSION" --packTitle Roundhouse \
    --runtime osx-arm64 --channel "$CHANNEL" --packDir "$staging/bins" --mainExe roundhouse-desktop \
    --plist "$staging/Info.plist" --icon "$staging/AppIcon.icns" --signEntitlements "$HERE/Roundhouse.entitlements" \
    --noInst --outputDir "$out/releases" ${signing[@]+"${signing[@]}"}
  rm -rf "$out/Roundhouse.app"
  ditto -x -k "$out/releases/$PACK_ID-$CHANNEL-Portable.zip" "$out"
  signed="$([ -n "$sign" ] && echo yes || echo no)" notarized="$([ -n "$notary" ] && echo yes || echo no)"
  check "$out/Roundhouse.app" "$signed" "$notarized"
  hub="$out/releases/$(hub_archive_name "$CHANNEL")"
  hub_archive "$out/Roundhouse.app/Contents/MacOS" "$hub"
  check_hub "$hub" "$out/Roundhouse.app" "$signed" "$notarized"
  echo "Packaged $VERSION, build $BUILD:"
  echo "  $out/Roundhouse.app"
  echo "  $out/releases/$PACK_ID-$CHANNEL-Portable.zip"
  echo "  $hub"
  echo "It's a release build, so opening it uses your own hub and data. To try it on throwaway ones, run it directly,"
  echo "since \`open\` doesn't pass the environment on, then stop the hub it started:"
  echo "  export ROUNDHOUSE_HOME=\"\$(mktemp -d)\" ROUNDHOUSE_WORKSPACES=\"\$(mktemp -d)\""
  echo "  \"$out/Roundhouse.app/Contents/MacOS/roundhouse-desktop\""
  echo "  \"$out/Roundhouse.app/Contents/MacOS/roundhouse\" hub stop"
}

[ "$(uname)" = Darwin ] || die "packaging is macOS only"
allow_dirty=no out="" prebuilt="" sign="" keychain="" notary=""
while [ $# -gt 0 ]; do
  case "$1" in
    --allow-dirty) allow_dirty=yes ;;
    --out) out="${2:?--out needs a directory}"; shift ;;
    --prebuilt) prebuilt="$(cd "${2:?--prebuilt needs a directory}" && pwd)"; shift ;;
    --print-version) version; exit ;;
    --sign) sign="${2:?--sign needs an identity}"; shift ;;
    --keychain) keychain="${2:?--keychain needs a path}"; shift ;;
    --notary-profile) notary="${2:?--notary-profile needs a name}"; shift ;;
    *) die "unknown option $1. See the top of this script" ;;
  esac
  shift
done
[ -n "$sign" ] || [ -z "$keychain$notary" ] || die "--keychain and --notary-profile are for signing, so they need --sign"
# A dirty build's stamp is when it was built, which this run couldn't know.
[ -z "$prebuilt" ] || [ "$allow_dirty" = no ] || die "--prebuilt is for a clean commit's binaries, not --allow-dirty"
if [ -z "$out" ]; then
  out="$(target_dir)/package"
  rm -rf "$out/releases"
fi
mkdir -p "$out"
package "$allow_dirty" "$(cd "$out" && pwd)" "$prebuilt" "$sign" "$keychain" "$notary"
