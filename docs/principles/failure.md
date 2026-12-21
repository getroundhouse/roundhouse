# When a process dies or a peer is slow

## A process that dies

**Assume any process can die without cleanup. Start with no recovery.** What are the actual consequences of leaving the work unfinished? Are they significant enough to justify the complexity of recovery? If so, prefer the coarsest safe recovery. Failing an entire operation, workspace or connection and letting the user start over may be enough. Require a compelling reason to do more.

**The hub records a prompt before doing anything else with it.** It logs subsequent failures.

### Losing the connection

A worker and its agents survive a hub restart. The worker numbers outgoing events and keeps them until the hub acknowledges recording them. The hub discards duplicates, so each event is recorded once. *Not built:* a remote worker.

**Silence doesn't prove a worker died.** Mark the workspace disconnected until the worker dials back, its provider confirms it's gone, the user ends the workspace or someone runs `roundhouse hub stop`. Once the provider is certain no worker remains, the hub cleans up and starts a replacement automatically.

- On every connection the worker reports prompts handed to each agent but still untaken, and approvals still pending. The hub supplies only what's missing. A dropped connection alone never means a prompt was dropped. *Not built:* this guarantee for prompts starting an agent or sent during worker replacement.
- Fail reads and one-off requests on disconnect, including workspace creation and setup. Don't wait for reconnection.
- A goodbye, a user stopping or archiving the workspace, or a connected worker missing a call deadline ends the worker immediately. *Not built:* worker goodbyes and stopping or archiving disconnected workspaces. Until the provider confirms an exit, `roundhouse hub stop` is the way out.

### Ending work

- **A dead worker takes its work with it.** Record agent exits, drop delivered but untaken prompts and cancel pending approvals. Never replay a turn. A prompt never handed over starts a new agent.
- **Bound work without a hub.** After ten minutes, stop agents and terminals. Keep dialing with unacknowledged events until an outer deadline, such as a day. *Not built:* the worker currently exits at ten minutes.
- **Stop whole process groups.** Workers, agents and setup scripts each start in a separate group. A provider's `end_worker` cleans up survivors. Even if `end_worker` never ran, the local provider stops surviving processes before starting a replacement. It identifies them by the PIDs and start times the previous worker recorded.
- **Replace a live worker only when the workspace is idle.** Record work before requesting a worker. A turn, approval, background task, setup script, open terminal, outstanding worker call or disconnected worker all prevent replacement.

### Graceful shutdown

**Never rely on graceful shutdown for crash recovery.** Give admitted [rRPC commands](../../crates/rrpc/README.md#draining-commands) a bounded chance to finish.

- **Desktop Quit** automatically waits for outgoing commands already admitted on active connections, except activity reports. Later commands don't extend that wait. Track a larger operation in [`AppTasks`](../standards/concurrency.md#what-shutdown-waits-for) when the risk of losing work outside the drain justifies delaying Quit. The same deadline applies.
- **The hub** closes admission across Client 7 connections and gives incoming command exchanges [one shared deadline](../decisions/rrpc-server-shutdown.md). It also waits for token renewals before releasing its lock because the old tokens may already be invalid.

**A drain can finish without confirming a change.** A disconnect can end an attempt. Check the reply or the resulting state.

On an explicit `roundhouse hub stop`, the hub stops workers and their agents before exiting. A successful reply confirms acceptance. Check process exit separately.

### Files

- Use a permanent lock file beside the resource so every process locks the same file and the OS releases the lock on death. To mark a program file in use, lock that file directly. *Unconfirmed.*
- Write shared files under a temporary name in the destination directory. Link or rename only complete files into place. *Unconfirmed.*

## A peer that's slow

**A slow peer delays only itself.** Bound every wait on another process or outside system. Allow 15 seconds for GitHub. Stop a worker that takes over ten seconds to answer `GitCredentialSet` or `ToolServersSet`.

An agent's CLI sets the timeout for a tool server call. Connecting still has a deadline. A CLI can give up without closing the connection, leaving the call open until the server finishes or the CLI exits.

Limit each workspace to eight concurrent requests per server across all agents. Reject excess requests immediately and name the server. Count an event stream only until it starts. *Unconfirmed:* when to stop counting streams.

Run background work as separate jobs with deadlines. The scheduler starts jobs without waiting. Stop overdue jobs and log which job timed out and how far it got. *Not built:* coverage beyond pull requests, workspace changes, sign-ins and model lookups. *Unconfirmed.*
