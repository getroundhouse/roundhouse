# The parts and their boundaries

**Each workspace belongs to one hub.** Local and remote workspaces use the same interfaces, even when the client, hub and worker run on one computer.

| Part | Responsibility |
|---|---|
| Hub | Owns [shared state](state.md), makes decisions and coordinates work across clients and workers |
| Worker | Runs workspace operations, manages [each chat's agent](../../crates/worker-execution/src/execution/owner.rs) and reports what happened |
| Provider | Supplies the environment a worker runs in and manages its instance |
| Client | Shows what the hub sends, takes input and handles what's specific to the device |

## Where a change goes

**Design for desktop, phone and CLI from the start.** When changing a feature, check every client that offers it. Keep apps thin. Each app chooses which features to offer, puts views together and connects them to the platform.

- **Prefer one hub operation for one user action.** If clients would repeat the same sequence of calls to carry out an action, let the hub coordinate it. The hub also coordinates work that must continue after the app closes.
- **Put shared client logic in `client-core`.** This includes error wording and [sessions](../../crates/client-core/src/client/lists.rs). A reconnect preserves subscriptions only for the [same authenticated hub and device](../../crates/client-core/src/client/list_watch_tests.rs). Revoking access ends the session.
- **Build shared controls and views in [`client-ui`](../../crates/client-ui/src/lib.rs).** Let [components](../standards/components.md) adapt to the available space and input method. For example, the [attachment control](../../crates/client-ui/src/attachment_failure.rs) adapts to touch wherever it appears.
- **Each kind of content has one viewer.** Every host uses it so zoom, scrolling and keys agree everywhere. [`client-transcript`](../../crates/client-transcript/src/lib.rs) draws chat history.

## What crosses a boundary

- **Clients reach a workspace through its hub.** Only the worker runs the workspace's git, terminals and agents. Each workspace gets a [separate worker process](../decisions/hub-and-workers.md) so a crash stays in that workspace.
- **Any hub can use any [provider](../../crates/providers/src/lib.rs).** Use the capabilities and environment it declares. For example, [send a checkout path](../../crates/hub/src/hub/repo_source.rs) only when the worker shares the hub's filesystem. [Workers dial the hub directly](../decisions/workers-dial-the-hub.md), so losing the provider connection leaves them running.
- **Keep each service's messages and [delivery guarantees](protocol.md) with its declaration in `protocol`.** The receiver implements the handlers. A handler parses a request, calls one operation and maps its result so another protocol can use the same operation.
- **SQL stays in the crate that owns the database**, so one crate decides what a change to a table affects.

## Dependencies

The [layer test](../../tools/policy/tests/policy/dependencies/layers.rs) checks crate dependencies.

- **The hub and worker build independently.** Neither depends on the other. The hub, worker, CLI and `client-core` all build without GPUI.
- **Keep [rRPC independent of Roundhouse](../../tools/policy/tests/policy/dependencies/rrpc.rs).** Screens use generated clients. The app owns its [runtime](../decisions/client-runtime.md) and shared client code handles connections and recovery.
- **Audio, video and model crates use no UI or async runtime**, so any client can use them. *Unconfirmed.*
