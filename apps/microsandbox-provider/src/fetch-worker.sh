#!/bin/sh
# Fetches the archive of the hub at $WORKER_URL, and puts the worker it holds at $WORKER, once the archive's SHA-256 is
# $WORKER_SHA256. Nothing reads what was fetched before that, and none of it is left however this ends, so a worker
# there before stays as it was unless this one takes its place. Each comes from the environment, so nothing the hub
# said is part of this script's text.
set -eu

fetching="$WORKER.fetching"
rm -rf "$fetching"
mkdir -p "$fetching"
trap 'rm -rf "$fetching"' EXIT

command -v curl > /dev/null || { echo "the sandbox has no curl, which setting it up installs" >&2; exit 1; }
curl --fail --silent --show-error --location --globoff --proto '=http,https' --proto-redir '=http,https' \
  --max-time "$WORKER_FETCHED_WITHIN" --output "$fetching/hub.tar.gz" --url "$WORKER_URL"

fetched="$(sha256sum "$fetching/hub.tar.gz" | cut -d ' ' -f 1)"
if [ "$fetched" != "$WORKER_SHA256" ]; then
  echo "what's there isn't the archive the hub's release published: its SHA-256 is $fetched, not $WORKER_SHA256" >&2
  exit 1
fi

# As whoever runs this, root in a sandbox, and not as whoever packed the archive, whose number can be a user's there.
tar -xzf "$fetching/hub.tar.gz" --no-same-owner -C "$fetching" roundhoused
chmod 755 "$fetching/roundhoused"
mv "$fetching/roundhoused" "$WORKER"
