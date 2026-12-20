#!/usr/bin/env bash
# Cargo can reuse a linked executable after the linker changes. Keep this hash in every restore prefix for target/.
set -euo pipefail
export LC_ALL=C

# Later lines can include installation paths, which vary between runners.
versions=()
record() {
  local output
  if ! output=$("$@") || [[ -z "${output%%$'\n'*}" ]]; then
    echo "error: could not read the version from $*" >&2
    exit 1
  fi
  versions+=("$1=${output%%$'\n'*}")
}

for tool in rustc cargo cc c++ gcc g++ clang ld.mold ar as ld make cmake pkg-config; do
  record "$tool" --version
done
# Only x86 libvpx uses NASM. Only jobs building Ghostty install Zig.
if [[ $(uname -m) == x86_64 ]]; then record nasm -v; fi
case "$*" in
  --zig) record zig version ;;
  '') ;;
  *) echo "usage: $0 [--zig]" >&2; exit 2 ;;
esac

printf '%s\n' "${versions[@]}"
digest=$(printf '%s\n' "${versions[@]}" | sha256sum)
echo "hash=${digest%% *}" >> "$GITHUB_OUTPUT"
