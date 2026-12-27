#!/usr/bin/env bash
# Run the debug CLI in Git Bash with a fresh home so the test starts and stops its own hub.
set -euo pipefail
cd "$(dirname "$0")/../.."

work="${1:?Pass a new directory for the smoke test}"
mkdir "$work"
export ROUNDHOUSE_HOME="$work/home" ROUNDHOUSE_WORKSPACES="$work/workspaces"
cli=target/debug/roundhouse.exe
trap '"$cli" hub stop > /dev/null 2>&1 || true' EXIT
# Needs a hub, so it starts one.
"$cli" device list
"$cli" hub status | tee "$work/status.txt"
grep -q "started on demand" "$work/status.txt"
"$cli" hub stop
# A hub can take a moment to exit after replying, so ask until it has.
for _ in $(seq 50); do
  "$cli" hub status > "$work/stopped.txt" 2>&1 || true
  if grep -q "no hub is running" "$work/stopped.txt"; then break; fi
  sleep 0.2
done
cat "$work/stopped.txt"
grep -q "no hub is running" "$work/stopped.txt"
