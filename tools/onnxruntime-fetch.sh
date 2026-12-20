#!/usr/bin/env bash
# Puts Microsoft's build of ONNX Runtime in a cache, and prints the folder it's in. The ONNX encoder in
# `model-asr-nemotron` loads it from there in tests and the speech eval, and a shipped app from beside its executable,
# where the packaging scripts put the folder's files.
#
#   tools/onnxruntime-fetch.sh            This machine's
#   tools/onnxruntime-fetch.sh RUNTIME    Another's, by NuGet's runtime ID: osx-arm64, linux-x64, linux-arm64, win-x64
#                                         or win-arm64
#
#   ROUNDHOUSE_ONNXRUNTIME=$(tools/onnxruntime-fetch.sh) cargo run -p speech-eval --release -- hear FILE --engine onnx
#
# It comes from NuGet, where Microsoft publishes every platform's library in one package, which is checked against its
# SHA-256 below before it's opened.
set -euo pipefail

# renovate: datasource=nuget depName=Microsoft.ML.OnnxRuntime
ONNXRUNTIME_VERSION=1.24.4
ONNXRUNTIME_SHA256=4b978d5065b85e7004b6c6f60ca494bd978fbe6836cbf0a0b52d82b61ab99638

case "$(uname -s)" in
  Darwin) system=osx cache=${XDG_CACHE_HOME:-$HOME/Library/Caches} ;;
  Linux) system=linux cache=${XDG_CACHE_HOME:-$HOME/.cache} ;;
  MINGW* | MSYS* | CYGWIN*) system=win cache=${LOCALAPPDATA:?} ;;
  *) echo "no ONNX Runtime build for $(uname -s)" >&2; exit 1 ;;
esac
if [ $# -gt 0 ]; then
  rid=$1
else
  case "$(uname -m)" in
    x86_64 | amd64) arch=x64 ;;
    arm64 | aarch64) arch=arm64 ;;
    *) echo "no ONNX Runtime build for $(uname -m)" >&2; exit 1 ;;
  esac
  # Git's shell on Windows says x86_64 on arm64, where Windows runs it emulated.
  if [ "$system" = win ] && [ "${PROCESSOR_ARCHITECTURE:-}" = ARM64 ]; then arch=arm64; fi
  rid=$system-$arch
fi
case "$rid" in
  osx-arm64 | linux-x64 | linux-arm64 | win-x64 | win-arm64) ;;
  *) echo "no ONNX Runtime build for $rid" >&2; exit 1 ;;
esac

out=$cache/roundhouse-onnxruntime/$ONNXRUNTIME_VERSION/$rid
if [ -f "$out/.done" ]; then
  echo "$out"
  exit 0
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# Downloads a package and checks it, then takes the named files out of it into `$out`.
take() {
  local id=$1 version=$2 sha256=$3
  shift 3
  local lower
  lower=$(echo "$id" | tr '[:upper:]' '[:lower:]')
  local package=$work/$lower.$version.nupkg
  echo "downloading $id $version" >&2
  curl -fsSL --retry 3 -o "$package" "https://api.nuget.org/v3-flatcontainer/$lower/$version/$lower.$version.nupkg"
  local got
  if command -v sha256sum > /dev/null; then got=$(sha256sum "$package"); else got=$(shasum -a 256 "$package"); fi
  if [ "${got%% *}" != "$sha256" ]; then
    echo "$id $version isn't the package checked: its SHA-256 is ${got%% *}" >&2
    exit 1
  fi
  mkdir -p "$work/$lower"
  unzip -q -o "$package" "$@" -d "$work/$lower"
  for file in "$@"; do cp "$work/$lower/$file" "$out/"; done
}

rm -rf "$out"
mkdir -p "$out"
case "$rid" in
  osx-arm64)
    take Microsoft.ML.OnnxRuntime "$ONNXRUNTIME_VERSION" "$ONNXRUNTIME_SHA256" \
      runtimes/osx-arm64/native/libonnxruntime.dylib LICENSE ThirdPartyNotices.txt
    ;;
  linux-*)
    take Microsoft.ML.OnnxRuntime "$ONNXRUNTIME_VERSION" "$ONNXRUNTIME_SHA256" \
      "runtimes/$rid/native/libonnxruntime.so" LICENSE ThirdPartyNotices.txt
    ;;
  win-*)
    take Microsoft.ML.OnnxRuntime "$ONNXRUNTIME_VERSION" "$ONNXRUNTIME_SHA256" \
      "runtimes/$rid/native/onnxruntime.dll" LICENSE ThirdPartyNotices.txt
    ;;
esac
touch "$out/.done"
echo "$out"
