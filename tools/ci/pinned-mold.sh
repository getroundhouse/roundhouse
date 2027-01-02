#!/usr/bin/env bash
# Install the linker Clang finds for -fuse-ld=mold, under the name it looks for on each system. Ubuntu 22.04 ships an
# older version.
set -euo pipefail

arch=$(uname -m)
platform=linux
linker=ld.mold
case "$(uname -s)-$arch" in
  Darwin-arm64)
    # renovate: depName=rui314/mold datasource=github-release-attachments
    tag=v3.2.0
    sha256=de7f518a185be98fc7396b4f848155553225f0ab26a4a9f275e72be92747a842
    platform=macos
    linker=ld64.mold
    ;;
  Linux-aarch64)
    # renovate: depName=rui314/mold datasource=github-release-attachments
    tag=v3.2.0
    sha256=70a69c4df91862fc9eb56d0c154f1cc067cf4762510e1444092d7cdaa6ddcd1a
    ;;
  Linux-x86_64)
    # renovate: depName=rui314/mold datasource=github-release-attachments
    tag=v3.2.0
    sha256=3174680d11e98014a3e40f4c9e7746bdb895154762d711d017cf55fd2e5ca02d
    ;;
  *) echo "error: no mold pin for $(uname -s)-$arch" >&2; exit 1 ;;
esac

bin="${1:-$HOME/.local/bin}"
if [[ -n "${GITHUB_PATH:-}" ]]; then echo "$bin" >> "$GITHUB_PATH"; fi
if [[ "$("$bin/$linker" --version 2>/dev/null)" == mold*" ${tag#v} "* ]]; then exit 0; fi

mkdir -p "$bin"
work=$(mktemp -d "$bin/.mold.XXXXXXXX")
trap 'rm -r "$work"' EXIT
name="mold-${tag#v}-$arch-$platform"
curl -fsSL --retry 3 "https://github.com/rui314/mold/releases/download/$tag/$name.tar.gz" -o "$work/mold.tar.gz"
echo "$sha256  $work/mold.tar.gz" | sha256sum -c -
tar -xzf "$work/mold.tar.gz" -C "$work" "$name/bin/mold"
mv -f "$work/$name/bin/mold" "$bin/$linker"
