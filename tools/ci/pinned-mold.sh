#!/usr/bin/env bash
# Install the linker Clang finds for -fuse-ld=mold. Ubuntu 22.04 ships an older version.
set -euo pipefail

arch=$(uname -m)
case "$(uname -s)-$arch" in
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
if [[ "$("$bin/ld.mold" --version 2>/dev/null)" == "mold ${tag#v} "* ]]; then exit 0; fi

mkdir -p "$bin"
work=$(mktemp -d "$bin/.mold.XXXXXXXX")
trap 'rm -r "$work"' EXIT
name="mold-${tag#v}-$arch-linux"
curl -fsSL --retry 3 "https://github.com/rui314/mold/releases/download/$tag/$name.tar.gz" -o "$work/mold.tar.gz"
echo "$sha256  $work/mold.tar.gz" | sha256sum -c -
tar -xzf "$work/mold.tar.gz" -C "$work" "$name/bin/mold"
mv -f "$work/$name/bin/mold" "$bin/ld.mold"
