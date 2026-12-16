#!/usr/bin/env bash
# Zig builds Ghostty's terminal core for the desktop app.
set -euo pipefail

version="$(tools/ci/pinned-zig.sh version)"
zig_home="$HOME/.local/share/zig/$version"
if [ "$("$zig_home/zig" version 2>/dev/null)" != "$version" ]; then
  tools/ci/pinned-zig.sh install "$zig_home"
fi
echo "$zig_home" >> "$GITHUB_PATH"
