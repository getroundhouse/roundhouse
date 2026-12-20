#!/usr/bin/env bash
# A test's hub can take as long as its workers' 15s shutdown grace to stop, so this waits 30s. It takes every daemon on
# the machine as the tests', so it runs only in CI.
set -euo pipefail

if [ "${GITHUB_ACTIONS:-}" != true ]; then
  echo "error: this stops every Roundhouse hub and worker on the machine, so it runs only on a GitHub runner" >&2
  exit 1
fi

# Each name runs from its whole path, which can have spaces in it.
running() {
  pgrep -f '^/.*/(daemon_for_tests|worker_for_tests|roundhoused|roundhouse-worker|Roundhouse Hub|Roundhouse Worker)( |$)' || true
}

deadline=$((SECONDS + 30))
left="$(running)"
while [ -n "$left" ] && [ "$SECONDS" -lt "$deadline" ]; do
  sleep 0.05
  left="$(running)"
done
[ -z "$left" ] && exit 0
for pid in $left; do
  echo "::error::A process the tests started was still running 30s after them: $(ps -o pid=,args= -p "$pid" || echo "$pid")"
  kill -TERM "$pid" 2>/dev/null || true
done
exit 1
