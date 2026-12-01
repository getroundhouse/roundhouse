# shellcheck shell=bash
# Sourced by the packaging scripts, with HERE set to this directory.

# Names the packages, and the directory the app installs in on Windows.
# shellcheck disable=SC2034  # The scripts that source this use it.
PACK_ID=Roundhouse

die() { echo "error: $1" >&2; exit 1; }

# .NET finds the vpk dotnet-tools.json pins from this directory. Outside Windows it checks NuGet packages' signatures
# only when asked, and vpk comes from NuGet.
dotnet_here() {
  (cd "$HERE" && DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_NOLOGO=1 DOTNET_NUGET_SIGNATURE_VERIFICATION=true dotnet "$@")
}

dotnet_tools() {
  local sdk
  command -v dotnet > /dev/null || die "vpk needs the .NET SDK 8, 9 or 10, such as from \`brew install dotnet\`"
  sdk="$(dotnet_here --version)"
  case "${sdk%%.*}" in
    8 | 9 | 10) ;;
    *) die "vpk needs the .NET SDK 8, 9 or 10, and dotnet runs $sdk" ;;
  esac
  dotnet_here tool restore > /dev/null
}

# vpk also reads each option from a VPK_ variable, which would override the script that runs it.
refuse_vpk_variables() {
  local vpk_vars
  vpk_vars="$(compgen -e | grep '^VPK_' || true)"
  [ -z "$vpk_vars" ] || die "unset $(echo "$vpk_vars" | tr '\n' ' ')first, since vpk would take them over this script"
}

# vpk refuses a version that isn't newer than every one in the feed, but only after a build, so this stops before it.
check_newer() {
  local releases=$1 feed=$2 newer
  [ -f "$releases/$feed" ] || return 0
  newer="$(jq -r --arg version "$VERSION" '
    def parts: split("-")[0] | split(".") | map(tonumber);
    [.Assets[].Version | select(parts >= ($version | parts))] | first // empty' "$releases/$feed")"
  [ -z "$newer" ] || die "$releases already has version $newer, and vpk only adds a newer one than every one there.
Package into another --out"
}

full_package() {
  local releases=$1 feed=$2 full
  full="$(jq -r --arg version "$VERSION" \
    '[.Assets[] | select(.Version == $version and .Type == "Full") | .FileName] | first // empty' "$releases/$feed")"
  [ -n "$full" ] && [ -f "$releases/$full" ] || die "$feed doesn't list a full package for $VERSION that's there"
  echo "$full"
}

# `publish.py` lists the hub's archive in the feed by this name.
hub_archive_name() {
  echo "$PACK_ID-$VERSION-$1-hub.tar.gz"
}

# Runs with macOS's tar and GNU's.
hub_archive() {
  local bins=$1 archive=$2 held bin
  # macOS's tar adds a `._` file for each file's extended attributes unless it's told not to.
  COPYFILE_DISABLE=1 tar -czf "$archive" -C "$bins" roundhoused roundhouse
  held="$(tar -tzf "$archive" | sort)"
  [ "$held" = "$(printf '%s\n' roundhouse roundhoused)" ] || die "$(basename "$archive") holds more than the hub: $held"
  held="$(tar -tvzf "$archive")"
  for bin in roundhoused roundhouse; do
    grep -qE "^-rwxr-xr-x .* $bin\$" <<< "$held" || die "$(basename "$archive") doesn't hold $bin, executable"
  done
}
