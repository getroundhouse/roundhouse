#!/usr/bin/env bash
# Prints the OS packages ci.yml gives its Linux jobs, so whatever else builds on Linux installs the same ones.
#
#   tools/ci/linux-packages.sh
set -euo pipefail
cd "$(dirname "$0")/../.."

# The lines folded under LINUX_PACKAGES, up to the next comment or key.
packages="$(awk '
  /^  LINUX_PACKAGES: >-$/ { listed = 1; next }
  listed && /^    [^# ]/ { printf "%s ", $0; next }
  listed { exit }
' .github/workflows/ci.yml)"
if [ -z "${packages// /}" ]; then
  echo "error: .github/workflows/ci.yml lists no LINUX_PACKAGES" >&2
  exit 1
fi
echo "$packages"
