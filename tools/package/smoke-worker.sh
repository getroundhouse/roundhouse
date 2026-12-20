#!/usr/bin/env bash
# Packaging can run on another processor, so exercise the archive on the native build runner.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
# shellcheck source=SCRIPTDIR/vpk.sh
source "$HERE/vpk.sh"

bins=$1 build=$2 work=$3
mkdir -p "$work"
worker_archive "$bins" "$work" "$work/worker.tar.gz"
rm "$work/roundhoused"
tar -xzf "$work/worker.tar.gz" -C "$work"
worker="$work/roundhoused"
[ "$("$worker" --version)" = "roundhoused $build" ] || die "wrong worker build"
if "$worker" hub --help >/dev/null 2>&1; then
  die "the worker includes the hub"
fi
for role in codex-credential git-credential computer-helper delete start-in-session print-environment end-worker; do
  "$worker" "$role" --help >/dev/null
done
"$worker" worker --stdio --state-dir "$work/state" --workspaces-root "$work/workspaces" --clones-dir "$work/clones" </dev/null
