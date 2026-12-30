# When a process dies or a peer is slow

**Assume any process can die without cleanup, and start with no recovery.** What does leaving the work unfinished cost? If it's worth recovering, prefer the coarsest safe way. Failing the whole operation and letting the person start over may be enough.

## Reconnect reconciliation

**If work can survive a disconnect, design the protocol so the caller can reconstruct its state on reconnect.** A [timeout](../../crates/hub/src/scheduling/tests/recovering.rs) can close a connection while an agent keeps working. If the evidence is lost, make the uncertainty explicit.

For a chat, the hub needs to know both what happened while it was away and what the worker still has to do.

- **The worker accounts for every session command it admitted.** Once earlier connections can admit no more commands, the worker [reports what's outstanding](../../crates/protocol/src/worker/executions/events.rs). Every command admitted before then must have an outcome earlier in the stream or [appear in that report](../../crates/worker-execution/src/execution/lane.rs), even if it's still queued.
- **The hub [waits for both](../../crates/hub/src/scheduling/link.rs) before sending more commands.** It must catch up on the events and read the worker's report for this connection. If the same worker reconnects and a command is missing from both, the worker never admitted it.

**A replacement worker can't say what its predecessor did.** Preserve recorded outcomes. The hub can send a prompt it knows never reached the session. If delivery is uncertain, [only the person can resend it](../decisions/prompt-delivery.md). The agent may already have changed files.

## Worker lifetime

- **The hub never takes silence as proof that a worker is gone.** It [waits](../../crates/hub/src/hub/carrying_on/disconnected.rs) for the worker to dial back or its provider to confirm the loss.
- **Limit work without a hub to record it.** After [ten minutes](../../crates/worker/src/timers.rs), the worker stops its agents and terminals and [exits](../../crates/worker/src/serve/dialing.rs). *Not built:* [keep unacknowledged reports and try to reconnect longer](../decisions/silence-never-ends-a-worker.md).
- **An update [waits for an idle workspace](../../crates/hub/src/hub/builds/build_records.rs) before replacing a compatible worker.** Unknown counts as busy.
- **Start and stop managed programs as [process groups](../../crates/process/src/group.rs)** so stopping a program reaches its children too.

## Slow peers

**Give every operation that waits on I/O or another process a deadline.** A single [deadline](../standards/concurrency.md#when-to-register-before-returning) can cover queueing, retries and nested calls. A subscription can stay open indefinitely, but establishing it must have a timeout.

**Keep a slow peer from blocking unrelated work.** A caller timing out can leave work running. [Limit how much capacity one peer can hold](../../crates/worker/src/tools/proxy/under_way.rs) even after the caller gives up.

## Graceful shutdown

**Recovery must also work after a crash.** Give admitted commands a bounded chance to finish. See [what shutdown waits for](../standards/concurrency.md#what-shutdown-waits-for).

A [hub restart](../../crates/hub/src/run/shutdown.rs) leaves workers and agents running. An explicit `roundhouse hub stop` stops them. A reply confirms only that the hub accepted the request. Check separately that the process has exited.
