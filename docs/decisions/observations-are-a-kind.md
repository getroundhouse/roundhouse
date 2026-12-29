# The hub keeps observations separately from records

**Status** Decided, built in part. The hub uses [observation tables](../../crates/hub/src/hub/observations/tables.rs) for worktree changes, branches, agent reports and other readings. Some sources still have their own storage, including [GitHub's cache of checks and branch rules](../../crates/hub/src/github_cache/kept.rs).

**First recorded** 2026-11-22 in [#2407](https://github.com/getroundhouse/roundhouse/pull/2407).

The hub keeps its last reading of another owner's state as an [observation](../principles/what-the-hub-keeps.md#observations). A sidebar can show line counts for a workspace nobody has open, even if its worker has stopped. Clients can tell whether the counts are still current.

The records feed gives observations revisions so clients can compare copies just as they compare records. Each [subscription](subscription-per-view.md) can carry the mix of facts its view needs.

## Chosen over

- **Put readings on the records the hub owns.** Every change to a line count would send the workspace record again. Backups and migrations would include data the hub can discard.
- **Send readings without revisions.** Clients would need another way to tell which copy is newer when the same fact arrives through different reads.
- **Read from the owner on every request.** Each client would need a fresh query, sometimes starting a worker just to show a workspace.

## What it costs

The hub, protocol and `client-core` each need to handle observations. The cache file and hub database can't share a transaction, so records must remain usable if the cache disappears. A reading the hub can't request stays unknown until its owner reports again.
