# When a process dies or a peer is slow

## A process that dies

**Assume any process can die without cleanup. Start with no recovery.** What are the actual consequences of leaving the work unfinished? Are they significant enough to justify the complexity of recovery? If so, prefer the coarsest safe recovery. Failing an entire operation, workspace or connection and letting the user start over may be enough. Require a compelling reason to do more.

### Losing the connection

**Silence leaves the worker disconnected.** Wait for it to dial back. The hub can replace a disconnected worker automatically once the provider confirms it has gone. Fail reads and one-off calls on disconnect. Keep prompts the hub has accepted.

A person can end the wait with `roundhouse hub stop`. *Not built:* worker goodbyes and stopping or archiving disconnected workspaces.

A worker and its agents can survive a hub restart. See [the Worker 7 upgrade exception](versions.md#removing-requests). *Not built:* a remote worker.

On reconnect, catch up with [recorded outcomes](events.md#recording-one) and what the worker still has before sending more work.

**A [session command timeout](../../crates/hub/src/scheduling/tests/recovering.rs) can close the connection while the agent keeps working.** Check the outcome before repeating an action. A replacement worker can't say what its predecessor did. See [prompt delivery](../decisions/prompt-delivery.md).

### Ending work

- **On confirmed worker loss**, record exits, cancel pending approvals and preserve outcomes already recorded. A turn can finish before the worker reports idle. Never replay a turn.
- **Bound work without a hub.** After ten minutes, stop agents and terminals. Keep dialing with unacknowledged events until an outer deadline, such as a day. *Not built:* the worker currently exits at ten minutes.
- **Stop whole process groups.** Workers, agents and setup scripts each start in a separate group. A provider's `end_worker` cleans up survivors. Even if `end_worker` never ran, the local provider stops surviving processes before starting a replacement. It identifies them by the PIDs and start times the previous worker recorded.
- **Wait for idle to replace a compatible worker.** Record work before requesting a worker. A turn, approval, background task, setup script, open terminal, outstanding worker call or disconnected worker all prevent replacement.

### Graceful shutdown

**Recovery must also work after a crash.** Give admitted commands a bounded chance to finish. A disconnect can end the wait without confirming a change.

[Desktop Quit](../standards/concurrency.md#what-shutdown-waits-for) covers admitted outgoing commands. The [hub](../decisions/rrpc-server-shutdown.md) closes admission and drains incoming commands. It waits for token renewals before releasing its lock because the old tokens may already be invalid.

On an explicit `roundhouse hub stop`, the hub stops workers and their agents before exiting. A successful reply confirms acceptance. Check process exit separately.

### Files

- Use a permanent lock file beside the resource so every process locks the same file and the OS releases the lock on death. To mark a program file in use, lock that file directly. *Unconfirmed.*
- Write shared files under a temporary name in the destination directory. Link or rename only complete files into place. *Unconfirmed.*

## A peer that's slow

**A slow peer delays only itself.** Bound every wait on another process or outside system. Allow 15 seconds for GitHub. Stop a worker that takes over ten seconds to answer `GitCredentialSet` or `ToolServersSet`.

An agent's CLI sets the timeout for a tool server call. Connecting still has a deadline. A CLI can give up without closing the connection, leaving the call open until the server finishes or the CLI exits.

Limit each workspace to eight concurrent requests per server across all agents. Reject excess requests immediately and name the server. Count an event stream only until it starts. *Unconfirmed:* when to stop counting streams.

Run background work as separate jobs with deadlines. The scheduler starts jobs without waiting. Stop overdue jobs and log which job timed out and how far it got. *Not built:* coverage beyond pull requests, workspace changes, sign-ins and model lookups. *Unconfirmed.*
