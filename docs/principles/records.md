# Records

## What a record is

**A record holds state the hub owns.** That includes user input, Roundhouse's decisions and facts captured at a particular moment. Current branches belong to git and are [observations](observations.md). The branch checked out when a workspace was archived is a record.

Store records in the hub database unless they depend on a live process. [`Record`](../../crates/protocol/src/model/record.rs) lists the types clients sync.

- Distinguish unknown from absent or zero. Never record a guess.
- Keep frequently changing records small. Every update sends the whole record. Clients can read a subagent's history from its events.
- Store state no client displays separately. Changing it advances no record revision. A tool server's record can show sign-in status while its credentials stay private.
- Keep process-dependent records in memory. A terminal record lasts only as long as its worker. Use the same revision counter as persistent records. Hold the lock used for listing while changing the record and allocating its revision. *Unconfirmed.*

## Changing one

**Commit a record and its revision together.** If an event changes a record, include both in the event's transaction. A client receiving that event must already be able to read the updated record.

**Check preconditions as the hub acts.** A client's last read can already be stale. The request specifies the condition and the hub returns a distinct error code if it fails. For instance, `hub_shutdown_if_idle` returns `Conflict` if work has started. *Unconfirmed.*

**Release a gate before announcing completion.** A follow-up arriving during the final write waits for the gate to open. Otherwise a client that has already seen the completed record could get a stale `Conflict`.

## Keeping a copy

One counter per hub assigns revisions, including to removals. Advancing a session's log alone doesn't advance its record's revision.

Clients keep the newest revision of each record. After a gap, list again. The first list for each level on a new connection replaces the previous copy regardless of revision, since restoring a backup can reset the counter. See [synchronization](sync.md).
