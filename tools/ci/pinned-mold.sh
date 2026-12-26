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
    tag=v3.1.0
    sha256=32602187f7f472116b528c996ff0f2b6ec86c0f63f2fc0aeb166e5006ac4ba30
    platform=macos
    linker=ld64.mold
    ;;
  Linux-aarch64)
    # renovate: depName=rui314/mold datasource=github-release-attachments
    tag=v3.1.0
    sha256=0d909d590c4e4bdba49722cf7a6c5afabc1475823d27e5af677eb58bb8f4118e
    ;;
  Linux-x86_64)
    # renovate: depName=rui314/mold datasource=github-release-attachments
    tag=v3.1.0
    sha256=9254744b9abdc64614d3a1fdd9b651344f5e41d2519e1a17dc41ff65a37bd76d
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
