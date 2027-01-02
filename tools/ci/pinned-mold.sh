#!/usr/bin/env bash
# Clang looks for ld.mold or ld64.mold. On Windows rustc calls mold-link.exe directly.
set -euo pipefail

arch=$(uname -m)
extension=tar.gz
case "$(uname -s)" in
  Darwin) platform=macos; linker=ld64.mold ;;
  Linux) platform=linux; linker=ld.mold ;;
  *_NT-*)
    platform=windows
    linker=mold-link.exe
    extension=zip
    # Git Bash reports x86_64 on the Windows ARM64 runner.
    if [[ "${RUNNER_ARCH:-$PROCESSOR_ARCHITECTURE}" == ARM64 ]]; then arch=arm64; fi
    ;;
  *) echo "error: no mold pin for $(uname -s)" >&2; exit 1 ;;
esac

case "$platform-$arch" in
  macos-arm64)
    # renovate: depName=rui314/mold datasource=github-release-attachments
    tag=v3.2.0
    sha256=de7f518a185be98fc7396b4f848155553225f0ab26a4a9f275e72be92747a842
    ;;
  linux-aarch64)
    # renovate: depName=rui314/mold datasource=github-release-attachments
    tag=v3.2.0
    sha256=70a69c4df91862fc9eb56d0c154f1cc067cf4762510e1444092d7cdaa6ddcd1a
    ;;
  linux-x86_64)
    # renovate: depName=rui314/mold datasource=github-release-attachments
    tag=v3.2.0
    sha256=3174680d11e98014a3e40f4c9e7746bdb895154762d711d017cf55fd2e5ca02d
    ;;
  windows-arm64)
    # renovate: depName=rui314/mold datasource=github-release-attachments
    tag=v3.2.0
    sha256=bbdfbe2d84c7e0a06f8b6b139eb467efc09d38e9557a13a11811ecf5708ef8a4
    ;;
  windows-x86_64)
    # renovate: depName=rui314/mold datasource=github-release-attachments
    tag=v3.2.0
    sha256=855b1a7ae4ffc74899c23089893ba01de9cb69d74da618677aacd834461e55f1
    ;;
  *) echo "error: no mold pin for $platform-$arch" >&2; exit 1 ;;
esac

bin="${1:-$HOME/.local/bin}"
if [[ -n "${GITHUB_PATH:-}" ]]; then
  if [[ "$platform" == windows ]]; then
    cygpath -w "$bin" >> "$GITHUB_PATH"
  else
    echo "$bin" >> "$GITHUB_PATH"
  fi
fi
if [[ -n "${GITHUB_OUTPUT:-}" ]]; then echo "sha256=$sha256" >> "$GITHUB_OUTPUT"; fi
if [[ "$("$bin/$linker" --version 2>/dev/null)" == mold*" ${tag#v} "* ]]; then exit 0; fi

mkdir -p "$bin"
work=$(mktemp -d "$bin/.mold.XXXXXXXX")
trap 'rm -r "$work"' EXIT
name="mold-${tag#v}-$arch-$platform"
archive="$work/$name.$extension"
curl -fsSL --retry 3 "https://github.com/rui314/mold/releases/download/$tag/$name.$extension" -o "$archive"
echo "$sha256  $archive" | sha256sum -c -
if [[ "$platform" == windows ]]; then
  # Windows ships bsdtar, which reads ZIPs. Git Bash's GNU tar doesn't.
  "$(cygpath -S)/tar.exe" -xf "$archive" -C "$work" "bin/$linker"
  mv -f "$work/bin/$linker" "$bin/$linker"
else
  tar -xzf "$archive" -C "$work" "$name/bin/mold"
  mv -f "$work/$name/bin/mold" "$bin/$linker"
fi
