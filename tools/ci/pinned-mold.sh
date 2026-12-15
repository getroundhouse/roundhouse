#!/usr/bin/env bash
# Install the linker Clang finds for -fuse-ld=mold. Ubuntu 22.04 ships an older version.
set -euo pipefail

arch=$(uname -m)
case "$(uname -s)-$arch" in
  Linux-aarch64)
    # renovate: depName=rui314/mold datasource=github-release-attachments
    tag=v3.0.0
    sha256=52c759d3689babaea4c42af2f31062a74ab83e17ffb5a8090232534c67b70577
    ;;
  Linux-x86_64)
    # renovate: depName=rui314/mold datasource=github-release-attachments
    tag=v3.0.0
    sha256=6c90d4a474c7c0409dfb575be03a5345878ac14fdba18de8b40fa58c60121189
    ;;
  *) echo "error: no mold pin for $(uname -s)-$arch" >&2; exit 1 ;;
esac

bin="${1:-$HOME/.local/bin}"
if [[ -n "${GITHUB_PATH:-}" ]]; then
  echo "$bin" >> "$GITHUB_PATH"
  # Cargo doesn't know to relink a cached executable when only ld.mold changes.
  echo "MOLD_VERSION=$tag" >> "$GITHUB_ENV"
fi
if [[ "$("$bin/ld.mold" --version 2>/dev/null)" == "mold ${tag#v} "* ]]; then exit 0; fi

mkdir -p "$bin"
work=$(mktemp -d "$bin/.mold.XXXXXXXX")
trap 'rm -r "$work"' EXIT
name="mold-${tag#v}-$arch-linux"
curl -fsSL --retry 3 "https://github.com/rui314/mold/releases/download/$tag/$name.tar.gz" -o "$work/mold.tar.gz"
echo "$sha256  $work/mold.tar.gz" | sha256sum -c -
tar -xzf "$work/mold.tar.gz" -C "$work" "$name/bin/mold"
mv -f "$work/$name/bin/mold" "$bin/ld.mold"
