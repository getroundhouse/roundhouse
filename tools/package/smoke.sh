#!/usr/bin/env bash
# Checks a build's CLI and hub run, for the release workflow, since packaging is often for another processor and can't
# run them: both say they're BUILD, and the CLI starts a hub, finds it and stops it. The hub keeps its data and log in
# WORK/home.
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
says_build roundhoused "$(daemon_in "$bins")"
says_build roundhouse "$cli"
# Needs a hub, so it starts one.
"$cli" device list
"$cli" hub status | tee "$work/status.txt"
"$cli" hub stop
grep -q " version $build " "$work/status.txt" || { echo "error: the hub isn't build $build" >&2; exit 1; }
