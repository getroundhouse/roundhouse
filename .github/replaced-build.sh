#!/usr/bin/env bash
# Writes replaced=true to $GITHUB_OUTPUT when a newer merge's build replaced $JOB, which is cancelled before it gets a
# runner, so release.yml's publishing job leaves it to that merge. The jobs API can take a few seconds to say a build has
# finished, so this asks until it says one of the two.
set -euo pipefail

for _ in $(seq 12); do
  build="$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/$GITHUB_RUN_ID/jobs?per_page=100" \
    --jq '[.jobs[] | select(.name == env.JOB)] | select(length == 1) | .[0] | "\(.status) \(.conclusion) \(.runner_id)"')"
  [ -n "$build" ] || { echo "::error::This run has no one job named $JOB"; exit 1; }
  echo "The jobs API says $JOB is $build"
  case "$build" in
    "completed cancelled 0")
      echo "::notice::A newer merge's build replaced $JOB, so that merge's run releases it"
      echo "replaced=true" >> "$GITHUB_OUTPUT"
      exit 0
      ;;
    "completed success "[1-9]*) exit 0 ;;
  esac
  sleep 5
done
echo "::error::After a minute, the jobs API says $JOB is $build, so it neither built nor was replaced"
exit 1
