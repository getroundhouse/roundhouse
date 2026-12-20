#!/usr/bin/env bash
# Packaging can run on another processor. Check each program's version here and have the CLI start and stop
# a hub with its data and log in WORK/home.
#
#   tools/package/smoke.sh BINS BUILD WORK
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=SCRIPTDIR/../build.sh
source "$HERE/../build.sh"

[ $# -eq 3 ] || { echo "error: tools/package/smoke.sh BINS BUILD WORK. See the top of this script" >&2; exit 1; }
bins=$1 build=$2 work=$3
cli="$bins/roundhouse$EXE"
mkdir -p "$work"
export ROUNDHOUSE_HOME="$work/home" ROUNDHOUSE_WORKSPACES="$work/workspaces"
trap '"$cli" hub stop > /dev/null 2>&1 || true' EXIT
says_build() {
  local name=$1 program=$2 said
  said="$("$program" --version)"
  [ "$said" = "$name $build" ] || { echo "error: $name says it's \"$said\", not $build" >&2; exit 1; }
}
if [ -d "$bins/$HUB_BUNDLE" ]; then
  daemon="$bins/$HUB_BUNDLE/Contents/MacOS/$HUB_PROGRAM"
  worker="$bins/$HUB_BUNDLE/Contents/Helpers/$WORKER_PROGRAM"
else
  daemon="$bins/roundhoused$EXE"
  worker="$bins/roundhouse-worker$EXE"
fi
says_build roundhoused "$daemon"
says_build roundhouse-worker "$worker"
"$worker" worker --help > /dev/null
if "$worker" hub --help > /dev/null 2>&1 || "$daemon" worker --help > /dev/null 2>&1; then
  echo "error: the hub and worker must be separate programs" >&2
  exit 1
fi
says_build roundhouse "$cli"
# Needs a hub, so it starts one.
"$cli" device list
"$cli" hub status | tee "$work/status.txt"
"$cli" hub stop
grep -q " version $build " "$work/status.txt" || { echo "error: the hub isn't build $build" >&2; exit 1; }
