#!/usr/bin/env bash
# Packages this checkout as Roundhouse.app with Velopack's `vpk`: the portable zip, the update package and feed, and
# the hub's archive. Unsigned unless it's given an identity. macOS on Apple silicon only, and needs `jq` and the .NET
# SDK for `vpk`. It also makes an archive of each provider `tools/build.sh --providers` built, which
# needs only `jq`.
#
#   tools/package/package.sh                  Package this commit, unsigned
#   tools/package/package.sh --allow-dirty    The same, with uncommitted changes in the build
#   tools/package/package.sh --out DIR        Write to DIR rather than target/package
#   tools/package/package.sh --prebuilt DIR   Package the binaries in DIR, which `tools/build.sh --package` built
#                                             from this commit
#   tools/package/package.sh --providers DIR  Make the archive of each provider in DIR, which `tools/build.sh
#                                             --providers` built from this commit, and not the app's package
#   tools/package/package.sh --print-version  Print the version this commit packages as, and stop
#   tools/package/package.sh --sign -         Sign ad hoc
#   tools/package/package.sh --sign IDENTITY [--keychain PATH] --notary-profile NAME
#       Sign with a Developer ID, named as `codesign -s` takes it, notarize with a notarytool profile and staple, then
#       check Gatekeeper takes it. A provider is a program by itself, which has nothing to staple a ticket to, so
#       it's checked against Apple's record of it
#
# Writes `releases/` and `Roundhouse.app`, unzipped from the portable zip. The default directory's `releases/` starts
# empty. Another directory's keeps what's there, and a package from an earlier version gets a delta to this one.
# With `--providers`, it writes only the archives, into whatever `releases/` holds, and DIR's `providers.json` beside
# `releases/`.
#
# To try updating from a feed other than the published one, package with ROUNDHOUSE_UPDATE_URL and
# ROUNDHOUSE_UPDATE_KEY set, and publish to it with a `roundhouse-publish` built with that key set too.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=SCRIPTDIR/../build.sh
source "$HERE/../build.sh"
# shellcheck source=SCRIPTDIR/vpk.sh
source "$HERE/vpk.sh"
ICONSET="$ROOT/apps/desktop/icons/working.iconset"
# The app's icon, which the hub's bundle holds too, each in its own Resources.
ICON=AppIcon.icns
# `roundhouse-publish` knows the feed and the downloads by this name.
CHANNEL=macos-arm64
# Apart from the one in Hub.Info.plist, which says why it can't change, so a change to one alone fails the check.
HUB_ID=dev.getroundhouse.hub
WORKER_ID=dev.getroundhouse.worker

stage() {
  local staging=$1 prebuilt=$2 bin plist hub="$1/bins/$HUB_BUNDLE"
  if [ -z "$prebuilt" ]; then
    build_release "$staging/bins"
  else
    mkdir "$staging/bins"
    for bin in "${BINARIES[@]}" "$NOW_PLAYING"; do
      cp "$prebuilt/$bin" "$staging/bins/$bin"
    done
  fi
  mkdir -p "$hub/Contents/Helpers" "$hub/Contents/MacOS" "$hub/Contents/Resources"
  mv "$staging/bins/roundhoused" "$hub/Contents/MacOS/$HUB_PROGRAM"
  mv "$staging/bins/roundhouse-worker" "$hub/Contents/Helpers/$WORKER_PROGRAM"
  cp "$HERE/Hub.Info.plist" "$hub/Contents/Info.plist"
  # vpk puts the app's icon in its Resources under the name it's given. The hub's bundle gets its own icon here.
  iconutil -c icns "$ICONSET" -o "$staging/$ICON"
  cp "$staging/$ICON" "$hub/Contents/Resources/$ICON"
  cp "$HERE/Info.plist" "$staging/Info.plist"
  for plist in "$staging/Info.plist" "$hub/Contents/Info.plist"; do
    plutil -replace CFBundleShortVersionString -string "$VERSION" "$plist"
    plutil -replace CFBundleVersion -string "$VERSION" "$plist"
    plutil -replace CFBundleIconFile -string "$ICON" "$plist"
  done
  # Seal inside out even for unsigned packages. vpk repeats this recursively when signing the desktop app.
  codesign --force --sign - "$hub/Contents/Helpers/$WORKER_PROGRAM"
  codesign --force --sign - "$hub"
}

hardened() {
  local value
  # Read whole before grep, which stops reading at the first match, so pipefail would count codesign's SIGPIPE.
  value="$(codesign -d --verbose=1 "$1" 2>&1)"
  grep -Eq '^CodeDirectory .*flags=0x[0-9a-f]+\([^)]*runtime' <<< "$value"
}

# Dies unless a program or a bundle is signed as vpk signs it, which the seal `stage` gives the hub's bundle isn't.
check_signed() {
  local file=$1 value expected
  hardened "$file" || die "$(basename "$file") isn't signed with the hardened runtime"
  expected="$(plutil -convert json -o - "$HERE/Roundhouse.entitlements")"
  value="$(codesign -d --entitlements - --xml "$file" 2> /dev/null | plutil -convert json -o - - 2> /dev/null || true)"
  [ "$value" = "$expected" ] || die "$(basename "$file") is signed with entitlements other than Roundhouse.entitlements"
}

check_versions() {
  local plist=$1/Contents/Info.plist key value
  for key in CFBundleShortVersionString CFBundleVersion; do
    value="$(plutil -extract "$key" raw "$plist")"
    [ "$value" = "$VERSION" ] || die "the $key of $(basename "$1") is $value, not $VERSION"
  done
}

check_arm64() {
  local value
  value="$(lipo -archs "$1")"
  [ "$value" = arm64 ] || die "$(basename "$1") is built for $value, not arm64"
}

# The daemon's bundle, in the app or out of the hub's archive.
check_hub_bundle() {
  local hub=$1 signed=$2 program="$1/Contents/MacOS/$HUB_PROGRAM" worker="$1/Contents/Helpers/$WORKER_PROGRAM" value
  check_versions "$hub"
  check_arm64 "$program"
  check_arm64 "$worker"
  value="$(plutil -extract CFBundleIconFile raw "$hub/Contents/Info.plist")" || die "$HUB_BUNDLE names no icon"
  [ -f "$hub/Contents/Resources/$value" ] || die "$HUB_BUNDLE doesn't hold its icon, $value"
  # Before its program runs, since macOS tells whoever is at the screen that a bundle it won't run is damaged.
  codesign --verify --deep --strict "$hub" || die "$HUB_BUNDLE isn't as it was sealed"
  value="$(codesign -d --verbose=1 "$hub" 2>&1)"
  grep -qx "Identifier=$HUB_ID" <<< "$value" \
    || die "$HUB_BUNDLE isn't sealed as $HUB_ID: $(grep '^Identifier=' <<< "$value")"
  value="$(codesign -d --verbose=1 "$worker" 2>&1)"
  grep -qx "Identifier=$WORKER_ID" <<< "$value" || die "$WORKER_PROGRAM isn't signed as $WORKER_ID"
  value="$("$worker" --version)" || die "$WORKER_PROGRAM didn't run"
  [ "$value" = "roundhouse-worker $BUILD" ] || die "the worker says it's \"$value\", not $BUILD"
  value="$("$program" --version)" || die "the program of $HUB_BUNDLE didn't run"
  [ "$value" = "roundhoused $BUILD" ] || die "the daemon says it's \"$value\", not $BUILD"
  [ "$signed" = yes ] || return 0
  check_signed "$worker"
  check_signed "$hub"
}

# vpk changes the binaries when it signs them, so this checks the app it made.
check() {
  local app=$1 signed=$2 notarized=$3 bins=$1/Contents/MacOS file value
  check_versions "$app"
  for file in "${NOTICES[@]}"; do
    cmp "$HERE/$file" "$bins/$file" || die "the app is missing $file"
  done
  [ ! -e "$bins/roundhoused" ] || die "the app holds roundhoused beside $HUB_BUNDLE, which holds it too"
  [ ! -e "$bins/roundhouse-worker" ] || die "the app holds roundhouse-worker beside $HUB_BUNDLE"
  for file in roundhouse-desktop roundhouse "$NOW_PLAYING"; do
    check_arm64 "$bins/$file"
  done
  value="$("$bins/roundhouse" --version)"
  [ "$value" = "roundhouse $BUILD" ] || die "roundhouse says it's \"$value\", not $BUILD"
  # The app has no --version, since it opens a window, so its build is looked for in the binary.
  grep -qaF "$BUILD" "$bins/roundhouse-desktop" || die "roundhouse-desktop doesn't hold its build, $BUILD"
  check_hub_bundle "$bins/$HUB_BUNDLE" "$signed"
  [ "$signed" = yes ] || return 0
  codesign --verify --deep --strict "$app"
  for file in roundhouse-desktop roundhouse UpdateMac; do
    check_signed "$bins/$file"
  done
  # A library only the linker signed has no hardened runtime, and notarization would refuse it.
  hardened "$bins/$NOW_PLAYING" || die "$NOW_PLAYING isn't signed with the rest of the app"
  [ "$notarized" = yes ] || return 0
  # The `origin=` line names whose certificate it is, so it's left out.
  value="$(spctl --assess --type execute -vv "$app" 2>&1)" \
    || die "Gatekeeper refuses the app: $(grep -v '^origin=' <<< "$value")"
  grep -qx 'source=Notarized Developer ID' <<< "$value" \
    || die "Gatekeeper doesn't take the app as notarized: $(grep -v '^origin=' <<< "$value")"
  xcrun stapler validate "$app" > /dev/null || die "the app has no notarization ticket stapled to it"
}

# Dies unless the archive holds only what the hub's updater takes: nothing it refuses, and no `._` file, which it would
# unpack into the bundle.
check_hub_entries() {
  local archive=$1 held file
  # With `mac-ext` on, as it is on a Mac, tar lists no `._` file.
  held="$(tar --options '!mac-ext' -tzf "$archive")"
  ! grep -qE '(^|/)\._' <<< "$held" \
    || die "$(basename "$archive") holds a file of extended attributes: $(grep -E '(^|/)\._' <<< "$held")"
  ! grep -qvE "^(roundhouse\$|$HUB_BUNDLE/)" <<< "$held" || die "$(basename "$archive") holds more than the hub: $held"
  held="$(tar --options '!mac-ext' -tvzf "$archive")"
  ! grep -qv '^[d-]' <<< "$held" || die "$(basename "$archive") holds something other than files and folders: $held"
  for file in roundhouse "$HUB_BUNDLE/Contents/MacOS/$HUB_PROGRAM" "$HUB_BUNDLE/Contents/Helpers/$WORKER_PROGRAM"; do
    grep -qE "^-rwxr-xr-x .* $file\$" <<< "$held" || die "$(basename "$archive") doesn't hold $file, executable"
  done
}

# The hub's archive for a Mac: the daemon's bundle and the command line, as the app holds them.
mac_hub_archive() {
  local bins=$1 archive=$2
  # Without this, macOS's tar adds a `._` file for each file and folder that has extended attributes, and a bundle with
  # one in it isn't as it was sealed.
  COPYFILE_DISABLE=1 tar -czf "$archive" -C "$bins" "$HUB_BUNDLE" roundhouse
  check_hub_entries "$archive"
}

# Nothing notarizes the archive's files but notarizing the app, which holds the same ones.
check_hub() {
  local archive=$1 app=$2 signed=$3 notarized=$4 unpacked=$staging/hub file
  mkdir "$unpacked"
  tar -xzf "$archive" -C "$unpacked"
  for file in "$HUB_BUNDLE" roundhouse; do
    diff -r "$unpacked/$file" "$app/Contents/MacOS/$file" > /dev/null \
      || die "$file in $(basename "$archive") isn't the app's"
  done
  check_hub_bundle "$unpacked/$HUB_BUNDLE" "$signed"
  [ "$signed" = yes ] || return 0
  codesign --verify --strict "$unpacked/roundhouse" || die "roundhouse out of the app isn't signed"
  [ "$notarized" = yes ] || return 0
  for file in "$HUB_BUNDLE" "$HUB_BUNDLE/Contents/Helpers/$WORKER_PROGRAM" roundhouse; do
    codesign --verify --strict -R=notarized --check-notarization "$unpacked/$file" \
      || die "$file out of the app isn't notarized"
  done
}

package() {
  local allow_dirty=$1 out=$2 prebuilt=$3 sign=$4 keychain=$5 notary=$6 signing=() signed notarized hub
  prepare_vpk
  VERSION="$(version)"
  stamp "$allow_dirty"
  mkdir -p "$out/releases"
  check_newer "$out/releases" "releases.$CHANNEL.json"
  # Not local, because the trap outlives this function if anything fails.
  staging="$(mktemp -d)"
  trap 'rm -rf "$staging"' EXIT
  stage "$staging" "$prebuilt"
  stage_notice "$staging/bins"
  if [ -n "$sign" ]; then
    signing+=(--signAppIdentity "$sign")
    [ -z "$keychain" ] || signing+=(--keychain "$keychain")
    [ -z "$notary" ] || signing+=(--notaryProfile "$notary")
  fi
  # The portable zip and no installer. vpk's installer puts the app in /Applications as root, so every update would
  # then ask for an admin password. The entitlements go in even unsigned, so nothing else can choose them.
  dotnet_here vpk --skip-updates pack --packId "$PACK_ID" --packVersion "$VERSION" --packTitle Roundhouse \
    --runtime osx-arm64 --channel "$CHANNEL" --packDir "$staging/bins" --mainExe roundhouse-desktop \
    --plist "$staging/Info.plist" --icon "$staging/$ICON" --signEntitlements "$HERE/Roundhouse.entitlements" \
    --noInst --outputDir "$out/releases" ${signing[@]+"${signing[@]}"}
  rm -rf "$out/Roundhouse.app"
  ditto -x -k "$out/releases/$PACK_ID-$CHANNEL-Portable.zip" "$out"
  signed="$([ -n "$sign" ] && echo yes || echo no)" notarized="$([ -n "$notary" ] && echo yes || echo no)"
  check "$out/Roundhouse.app" "$signed" "$notarized"
  hub="$out/releases/$(hub_archive_name "$CHANNEL")"
  mac_hub_archive "$out/Roundhouse.app/Contents/MacOS" "$hub"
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

# Signs a provider's program as vpk signs the app's, but with no entitlements, since it uses nothing that needs one:
# its VMs run in microsandbox's own program.
sign_provider() {
  local program=$1 sign=$2 keychain=$3 with
  with=(--force --options runtime --sign "$sign")
  # Apple's timestamp, which notarizing needs and a signature made ad hoc can't have.
  [ "$sign" = - ] || with+=(--timestamp)
  [ -z "$keychain" ] || with+=(--keychain "$keychain")
  codesign "${with[@]}" "$program"
}

# Has Apple notarize a provider's program, in a zip, since it takes no program by itself. Its ticket can't be stapled
# to a program, so a Mac asks Apple for it the first time it runs one.
notarize_provider() {
  local program=$1 notary=$2 keychain=$3 zip said id profile
  zip="$provider_staging/$(basename "$program").zip"
  profile=(--keychain-profile "$notary")
  [ -z "$keychain" ] || profile+=(--keychain "$keychain")
  ditto -c -k "$program" "$zip"
  said="$(xcrun notarytool submit "$zip" "${profile[@]}" --wait 2>&1)" \
    || die "couldn't ask Apple to notarize $(basename "$program"): $said"
  rm -f "$zip"
  echo "$said"
  # It exits 0 for a submission Apple refused, so what it says is read.
  if ! grep -qE '^ *status: Accepted$' <<< "$said"; then
    id="$(awk '$1 == "id:" { print $2; exit }' <<< "$said")"
    # Apple's reasons, which only its log has.
    [ -z "$id" ] || xcrun notarytool log "$id" "${profile[@]}" || true
    die "Apple didn't notarize $(basename "$program")"
  fi
}

# Dies unless a provider's program is this build's, for Apple silicon, signed as `sign_provider` signs it, and runs.
check_provider() {
  local program=$1 name=$2 signed=$3 notarized=$4 value
  grep -qaF "$BUILD" "$program" || die "roundhouse-$name isn't build $BUILD"
  check_arm64 "$program"
  if [ "$signed" = yes ]; then
    codesign --verify --strict "$program" || die "roundhouse-$name isn't as it was signed"
    hardened "$program" || die "roundhouse-$name isn't signed with the hardened runtime"
    value="$(codesign -d --entitlements - --xml "$program" 2> /dev/null || true)"
    [ -z "$value" ] || die "roundhouse-$name is signed with entitlements, and a provider has none"
  fi
  if [ "$notarized" = yes ]; then
    codesign --verify --strict -R=notarized --check-notarization "$program" \
      || die "roundhouse-$name isn't notarized"
  fi
  # Last, since a Mac won't run one signed with a Developer ID until it's notarized.
  value="$("$program" describe)" || die "roundhouse-$name didn't run"
  [ "$(jq -r .name <<< "$value")" = "$name" ] || die "roundhouse-$name says it's \"$value\", not the provider $name"
}

# The archive of each provider in `built`, signed and notarized as the app is.
package_providers() {
  local out=$1 built=$2 sign=$3 keychain=$4 notary=$5 name names program archive held signed notarized
  VERSION="$(version)"
  stamp no
  mkdir -p "$out/releases"
  # Not local, because the trap outlives this function if anything fails.
  provider_staging="$(mktemp -d)"
  trap 'rm -rf "$provider_staging"' EXIT
  signed="$([ -n "$sign" ] && echo yes || echo no)" notarized="$([ -n "$notary" ] && echo yes || echo no)"
  names="$(built_providers "$built")"
  echo "Packaged $VERSION's providers for a Mac, build $BUILD:"
  for name in $names; do
    program="$provider_staging/roundhouse-$name"
    [ -f "$built/roundhouse-$name" ] || die "$built has no roundhouse-$name"
    cp "$built/roundhouse-$name" "$program"
    # An artifact's download loses it.
    chmod 755 "$program"
    [ -z "$sign" ] || sign_provider "$program" "$sign" "$keychain"
    [ -z "$notary" ] || notarize_provider "$program" "$notary" "$keychain"
    check_provider "$program" "$name" "$signed" "$notarized"
    archive="$out/releases/$(provider_archive_name "$CHANNEL" "$name")"
    program_archive "$program" "$archive"
    # With `mac-ext` on, as it is on a Mac, tar lists no `._` file.
    held="$(tar --options '!mac-ext' -tzf "$archive")"
    [ "$held" = "roundhouse-$name" ] || die "$(basename "$archive") holds more than the provider: $held"
    echo "  $archive"
  done
  # What the providers said of themselves, which `roundhouse-publish` lists them by, beside their archives.
  cp "$built/providers.json" "$out/providers.json"
}

[ "$(uname)" = Darwin ] || die "packaging is macOS only"
allow_dirty=no out="" prebuilt="" providers="" sign="" keychain="" notary=""
while [ $# -gt 0 ]; do
  case "$1" in
    --allow-dirty) allow_dirty=yes ;;
    --out) out="${2:?--out needs a directory}"; shift ;;
    --prebuilt) prebuilt="$(cd "${2:?--prebuilt needs a directory}" && pwd)"; shift ;;
    --providers) providers="$(cd "${2:?--providers needs a directory}" && pwd)"; shift ;;
    --print-version) version; exit ;;
    --sign) sign="${2:?--sign needs an identity}"; shift ;;
    --keychain) keychain="${2:?--keychain needs a path}"; shift ;;
    --notary-profile) notary="${2:?--notary-profile needs a name}"; shift ;;
    *) die "unknown option $1. See the top of this script" ;;
  esac
  shift
done
[ -n "$sign" ] || [ -z "$keychain$notary" ] || die "--keychain and --notary-profile are for signing, so they need --sign"
# `check` runs the hub's bundle, and a Mac won't run one signed with a Developer ID until it's notarized. It tells whoever
# is at its screen so.
[ -z "$sign" ] || [ "$sign" = - ] || [ -n "$notary" ] || die "--sign with a Developer ID needs --notary-profile too"
# A dirty build's stamp is when it was built, which this run couldn't know.
[ -z "$prebuilt$providers" ] || [ "$allow_dirty" = no ] \
  || die "--prebuilt and --providers are for a clean commit's programs, not --allow-dirty"
[ -z "$prebuilt" ] || [ -z "$providers" ] \
  || die "--providers makes the providers' archives alone, so it takes no --prebuilt"
if [ -z "$out" ]; then
  out="$(target_dir)/package"
  [ -n "$providers" ] || rm -rf "$out/releases"
fi
mkdir -p "$out"
if [ -n "$providers" ]; then
  package_providers "$(cd "$out" && pwd)" "$providers" "$sign" "$keychain" "$notary"
else
  package "$allow_dirty" "$(cd "$out" && pwd)" "$prebuilt" "$sign" "$keychain" "$notary"
fi
