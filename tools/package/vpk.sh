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

prepare_vpk() {
  # vpk also reads each option from a VPK_ variable, which would override the script that runs it.
  local vpk_vars
  vpk_vars="$(compgen -e | grep '^VPK_' || true)"
  [ -z "$vpk_vars" ] || die "unset $(echo "$vpk_vars" | tr '\n' ' ')first, since vpk would take them over this script"
  command -v dotnet > /dev/null || die "vpk needs the .NET SDK"
  dotnet_here tool restore >&2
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

# Standalone hub archives carry the notices in the daemon's long help.
NOTICES=(minicbor.txt zstd.txt duckdb.txt)
stage_notice() {
  local file
  for file in "${NOTICES[@]}"; do
    cp "$HERE/$file" "$1/$file"
  done
}

# Puts ONNX Runtime's files for NuGet's runtime ID `rid` in `bins`, beside `roundhouse-desktop`, where dictation's
# encoder loads `library` from. Its licence and notices are named for it, so they aren't read as the app's. The files in
# `onnxruntime/` go with them, to say where the source of the Eigen inside it is, as
# `docs/decisions/onnxruntime-with-eigen.md` says. Lists what it put there in ONNXRUNTIME_FILES, for
# `check_onnxruntime`.
stage_onnxruntime() {
  local bins=$1 rid=$2 library=$3 fetched file name
  fetched="$("$ROOT/tools/onnxruntime-fetch.sh" "$rid")" || die "couldn't fetch ONNX Runtime for $rid"
  [ -f "$fetched/$library" ] || die "ONNX Runtime for $rid has no $library"
  ONNXRUNTIME_FILES=()
  for file in "$fetched"/* "$HERE"/onnxruntime/*; do
    case "${file##*/}" in
      LICENSE) name=onnxruntime-LICENSE.txt ;;
      ThirdPartyNotices.txt) name=onnxruntime-ThirdPartyNotices.txt ;;
      *) name="${file##*/}" ;;
    esac
    cp "$file" "$bins/$name"
    ONNXRUNTIME_FILES+=("$name")
  done
}

# Dies unless `held`, the paths of a package's files, has each of ONNX Runtime's files in `dir`, the app's folder.
check_onnxruntime() {
  local package=$1 dir=$2 held=$3 file
  : "${ONNXRUNTIME_FILES[0]:?stage_onnxruntime comes first}"
  for file in "${ONNXRUNTIME_FILES[@]}"; do
    grep -qxF "$dir/$file" <<< "$held" || die "$package doesn't hold ONNX Runtime's $file in $dir, beside the app"
  done
}

# `roundhouse-publish` lists the hub's archive in the feed by this name.
hub_archive_name() {
  echo "$PACK_ID-$VERSION-$1-hub.tar.gz"
}

worker_archive_name() {
  echo "$PACK_ID-$VERSION-$1-worker.tar.gz"
}

# As `Work::archive_name` in `tools/publish` names the archive of the provider `name` on `channel`.
provider_archive_name() {
  echo "$PACK_ID-$VERSION-$1-provider-$2.tar.gz"
}

# The names of the providers `tools/build.sh --providers` built into a directory.
built_providers() {
  [ -f "$1/providers.json" ] || die "$1 has no providers.json, which \`tools/build.sh --providers\` writes"
  jq -r '.[].name' "$1/providers.json"
}

# Workers and providers ship as one executable at the archive root.
program_archive() {
  local program=$1 archive=$2 held name
  name="$(basename "$program")"
  # Without this, macOS's tar adds a `._` file for a program that has extended attributes.
  COPYFILE_DISABLE=1 tar -czf "$archive" -C "$(dirname "$program")" "$name"
  held="$(tar -tvzf "$archive")"
  [ "$(wc -l <<< "$held")" -eq 1 ] || die "$(basename "$archive") holds more than $name: $held"
  grep -qE "^-rwxr-xr-x .* $name\$" <<< "$held" || die "$(basename "$archive") doesn't hold $name, executable"
}

# Existing sandbox providers look for roundhoused at the archive root.
worker_archive() {
  local bins=$1 staging=$2 archive=$3
  cp "$bins/roundhouse-worker" "$staging/roundhoused"
  program_archive "$staging/roundhoused" "$archive"
}

# Linux's. A Mac's holds the daemon in a bundle, and package.sh makes it.
hub_archive() {
  local bins=$1 archive=$2 held bin
  local programs=(roundhouse roundhouse-worker roundhoused)
  tar -czf "$archive" -C "$bins" "${programs[@]}"
  held="$(tar -tzf "$archive" | LC_ALL=C sort)"
  [ "$held" = "$(printf '%s\n' "${programs[@]}")" ] || die "$(basename "$archive") has unexpected contents: $held"
  held="$(tar -tvzf "$archive")"
  for bin in "${programs[@]}"; do
    grep -qE "^-rwxr-xr-x .* $bin\$" <<< "$held" || die "$(basename "$archive") doesn't hold $bin, executable"
  done
}
