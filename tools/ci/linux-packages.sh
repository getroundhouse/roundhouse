#!/usr/bin/env bash
# The Linux dependencies shared by CI, its runner image and the development sandbox.
set -euo pipefail

packages=(
  # GPUI
  pkg-config cmake clang libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-xcb-dev libxcb1-dev
  libfontconfig-dev libfreetype-dev libvulkan-dev libssl-dev libzstd-dev
  # ALSA for cpal and NASM for libvpx
  libasound2-dev nasm
  # Chrome for Testing and jq to read the Stable version for its cache key.
  jq
  libasound2t64 libatk1.0-0t64 libatk-bridge2.0-0t64 libatspi2.0-0t64 libcairo2 libcups2t64 libdbus-1-3 libgbm1
  libglib2.0-0t64 libnspr4 libnss3 libpango-1.0-0 libxcomposite1 libxdamage1 libxfixes3 libxkbcommon0 libxrandr2
)
echo "${packages[*]}"
