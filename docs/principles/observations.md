# Observations

**An observation is the hub's last reading of state someone else owns.** The hub can lose its cache and ask again, or wait until the owner reports again. See [keeping observations](keeping-observations.md) for storage and delivery.

## What an observation is

- **Separate a decision from the data behind it.** The workspace record links to the pull request the hub chose. GitHub supplies its status. Deleting or reusing a branch can make that choice impossible to reconstruct.
- **Derived values are observations if any input is an observation.** Recompute them whenever an input changes.
- **State derived solely from the log belongs on a record.** A run's claims remain a record even when the hub repairs missing claims from a launch reply or on reconnect to a surviving worker.
- **The progress of a refresh is a separate in-memory record.** After restart the hub can check requests against a cached model catalog while refreshing it. *Unconfirmed.*

## Freshness

| `Observed<T>` | Meaning |
|---|---|
| `NotKnown` | Never read or since discarded. An empty result is different |
| `Current` | Actively kept up to date |
| `AsOf` | Last read at `as_of_ms` on the hub's clock |

Treat an unrecognized variant as `NotKnown`. Each reading replaces the whole observation. Advance its revision and notify clients only when what they see changes.

## Size

**Send the whole value unless it's too large for every subscriber to keep.** Then send a summary with versions for each detail. Clients fetch details on demand through the hub, in pages when necessary, and reread them only when their versions change. The hub keeps no copy of those details.

- A workspace summary lists at most 5,000 changed files, tracked first, then untracked, each group in path order. Totals cover every file. The client reports the omitted count. Request a file's diff separately.
- The sidebar gets each conversation's API cache state at hub level. Of the context size, send only whether a cache rewrite would cost anything. Update when a request arrives while the agent is idle, a turn ends or the cache empties. *Unconfirmed.*
