# The parts and what each one does

**Each workspace belongs to one hub.** The hub owns its state, the worker runs its processes and the provider manages the instance.

**Clients talk only to hubs.** A client never accesses git, a terminal or an agent directly.

## Hubs

- Every hub serves the same API and runs the same code. Local, self-hosted and hosted hubs differ only in storage and authentication. *Not built:* hosted hubs.
- The hub stores workspaces, sessions and event logs. It handles anything that must continue without a client, including queued prompts and automatic approvals. Closing the app stops no agent.
- The hub runs independently of whatever starts, updates or stops it. It reports status and shuts down cleanly on `SIGTERM`.
- Answer from stored state whenever possible. Reading an idle workspace shouldn't require starting a worker.
- Automation preserves explicit choices. For example, discovering a disconnected installation again doesn't reconnect it. Only the user changes an existing default GitHub account. *Unconfirmed.*

## Workers and providers

**Each workspace gets a separate worker process and provider instance**, even on the hub's machine. A crash stays within one workspace.

Workers run agents, terminals and git, report events and read machine-local state, including files and the machine's `gh` login. The hub runs no git. It handles user input and calls GitHub directly, so data stays available without a worker. It reads a connected `gh` login only on its own machine.

**Any hub can use any provider.** The hub runs each provider as a separate program over the provider protocol. The provider decides [how to reach its machines](../decisions/providers-reach-their-own-machines.md). *Not built:* the local provider runs inside the hub through `Provider`.

- Give the provider a ticket to deliver to the worker. The [worker dials the hub](../decisions/workers-dial-the-hub.md) directly, so stopping the provider leaves workers running.
- Scope instances to the persistent hub ID sent in each hello. On startup, list instances and report unknown ones. Destroying them could lose live work after restoring a backup. *Not built:* startup reconciliation.
- Use the capabilities and environment the provider declares. Default to `WorkerFilesystem::Separate` so a worker never receives a hub path unless the filesystem is shared.

## Clients

[Clients dial the hub](../decisions/clients-dial-the-hub.md) over iroh. Both the loopback and relay endpoints admit listed keys. A local client registers its key in the hub's user-only data directory. A remote device pairs with a single-use code from `roundhouse device pair`.

Every listed client acts as the hub's user. It can stop, restart and update the hub and pair or revoke devices. `hub_status`, `hub_shutdown` and `hub_restart` require no hello.
