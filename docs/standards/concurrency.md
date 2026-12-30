# Concurrency

**Who can still act after the caller leaves?** Name the owner, what dropping the reply cancels and what survives a reconnect. For shutdown, say what the wait covers and what completion proves.

## When commands can change the same state

**Choose the smallest owner that can order the decisions.** The [hub](../../crates/hub/src/scheduling/owner.rs) schedules each chat in one task. The [worker](../../crates/worker-execution/src/execution/owner.rs) runs its agent in another. An [archive](../../crates/hub/src/lifecycle/decision.rs) closes admission across chats, so the workspace owns that decision.

- **Separate the [decision](../principles/state.md#make-state-transitions-explicit) from the wait.** Decide synchronously. Use the same facts to choose the next action and [explain the wait](../../crates/hub-scheduling/src/view.rs). Check admission in the transaction that authorizes the action. Publish after commit. Discard tentative state on failure.
- **Keep the owner responsive.** A [prompt handoff](../../crates/protocol/src/worker/executions/service.rs) can wait for approval. Let the answer and Stop through while it waits. Acknowledge admission promptly and report the outcome separately.
- **Check which attempt a result belongs to.** Tag slow work with its run or attempt. An old [setup result](../../crates/hub/src/lifecycle/tests.rs) must leave a newer attempt alone.

## Choose an owner

| The caller needs | Use | Check |
|---|---|---|
| Work only this caller needs | Await directly, use [`spawn_owned`](../../crates/client-core/src/runtime.rs) for a client task or `JoinSet` for a group. | Keep the handle or set in the parent. Dropping it requests cancellation. |
| A read for a view | Use [`use_query`](../../crates/client-ui/src/query.rs). Dropping the last handle requests cancellation. | The session rejects obsolete replies. The hook reads again on reconnect. |
| [Current state](../principles/protocol.md#subscriptions) | Use [`use_subscription`](../../crates/client-ui/src/subscription.rs) or [`ListWatch`](../../crates/client-core/src/client/lists.rs). | Identical reads share one watch until the last observer leaves. |
| An edit that survives the view | Start the command with a [command handle](gpui.md) or `.enqueue()` before yielding. | The connection owns one attempt. Dropping the reply ends observation. |
| Preparation or follow-up covered by Quit | Register the whole operation with [`AppTasks::submit`](../../crates/client-core/src/runtime.rs). | Await everything Quit should cover. Dropping the receiver leaves the task running. |
| Independent work | Use a supervisor or explain why you detach. | Name who handles failure and what stops the task. |
| A server command | Await each step. The runtime [finishes started commands](../../crates/rrpc/README.md#unary-calls) even if the caller leaves. | Bound each external wait. The call's deadline won't end it. |
| A remote job the user can cancel | Send a [cancellation request](../../crates/rrpc-jobs/src/service.rs) for that run. | An observer can leave independently. Confirm cleanup before reporting cancellation. |

**Replacing a read in the same slot?** Drop the independent `PendingQuery` first. That [frees the slot immediately](../../crates/rrpc-runtime/src/client.rs). Cancelling a [scheduled read](../../crates/client-core/src/client/commands.rs) can leave its task holding the query. Test with [one slot](../../crates/rrpc-runtime/src/ownership_tests.rs).

**Check what a timeout or `select!` drops.** Dropping a GPUI `Task` requests cancellation. Dropping a Tokio `JoinHandle` detaches the task.

## When to register before returning

**Register before yielding when order, capacity or Quit matters.** GPUI can close a view or start another edit before it polls a spawned task. Otherwise use an `async fn`.

- **Reserve order and capacity** with `.enqueue()`. An admission error means nothing went out. Order calls on one connection with the same [key](../../crates/rrpc/README.md#ordered-calls). Await the first result if the next action requires success.
- **Set one deadline at submission** for a shared budget. Count queueing and retries. Pass `.until(cx.deadline())` to nested rRPC calls and use `timeout_at` locally. Preserve earlier limits.

Admitted commands stay on the original connection. See [retry rules](../principles/protocol.md#mutations) and [cancellation on ordered streams](../../crates/rrpc/README.md#ordered-calls).

## Bound queued and active work separately

Prefer Tokio channels, including `blocking_recv` on a thread waiting on one queue. Use Flume only when it substantially simplifies [waiting on several inputs](../../crates/sound/src/microphone/stream/route.rs) or a similar requirement.

- **Default to bounded queues.** Before spawning, decide whether to wait for space, refuse, replace obsolete state or persist work through interruption. Reserve space before expensive preparation where practical. Spawning per send can leave unlimited tasks waiting.
- **Limit active work.** Dequeueing frees a slot. Use fixed consumers or acquire a semaphore permit before spawning and hold it through completion.

## Where work runs

Use the app's [shared Tokio runtime](../decisions/client-runtime.md) for concurrent client work. Pass a `Handle` to code starting tasks outside Tokio. Create Tokio timers inside those tasks. Keep UI state and input on GPUI and respect the [crate boundaries](../principles/layers.md).

**Check third-party constructors and destructors for blocking work.** Move finite blocking calls off GPUI and async workers with `spawn_blocking`. Aborting the task can't stop a call once it starts.

Keep dedicated threads for [thread affinity](../../crates/worker/src/terminals/shell/serving.rs) or [scheduling priority](../../crates/dictation/src/dictation/priority.rs).

## What shutdown waits for

**Rely on the desktop app's automatic rRPC drain for ordinary commands.** A save that prepares a patch can miss the drain. Track the whole save in `AppTasks` when the [cost of recovery](../principles/failure.md) justifies delaying Quit.

| Wait | What it includes | What completion means |
|---|---|---|
| [`drain_commands()`](../../crates/rrpc-runtime/src/channel.rs) | Outgoing commands outstanding when called. Later commands can start. | Each captured attempt ended. Timeout and disconnect count. |
| [`ServerDrain::begin_shutdown()`](../../crates/rrpc-runtime/src/drain.rs) | Closes admission permanently on all attached servers when called. Waits for exchanges that admitted a command and for their handlers. | Exchanges ended. A peer can abandon a reply. |
| [`Publishers::flush()`](../../crates/rrpc-runtime/src/outbox.rs) | Retained event positions captured on first poll. | Success means the peer acknowledged processing through those positions. |
| [`AppTasks::wait()`](../../crates/client-core/src/runtime.rs) | Tasks registered until the group first empties. It keeps accepting work. | Check results or unsaved state separately. A failed save also finishes. |

**Dropping either command drain leaves the work running.** An outgoing drain can overlap a later snapshot. Repeating `begin_shutdown()` waits for the same work and leaves admission closed.

**Cover every [desktop Quit path](../../apps/desktop/tests/ui/quitting_rrpc.rs).** Start [file saves](../../apps/desktop/src/saving.rs), then capture outgoing drains once on active connections before yielding. Exclude [activity reports](../../crates/client-core/src/client/application.rs). Wait for drains and app tasks together.

Share [two seconds](../../apps/desktop/src/timers.rs) across saves, drafts, drains, app tasks and runtime teardown. Keep working [resets the deadline and cutoff](../../apps/desktop/src/runtime.rs). [Restarting the local hub](../../apps/desktop/src/app/hub_source/source.rs) has a separate exit deadline.

The [main window](../../apps/desktop/src/main_window.rs) can close first. The native quit hook can run alone. Its wait must progress with the UI thread blocked. [GPUI](../../third_party/gpui/src/app.rs) can end its wait after 200 ms.

**Start [server shutdown](../decisions/rrpc-server-shutdown.md) from the host.** The drain includes the reply from the handler that requested shutdown. The [hub](../../crates/hub/src/run/shutdown.rs) gives all Client 7 peers [one shared second](../../crates/hub/src/incoming/clients.rs) before stopping services. Worker handoff is separate. A successful Stop reply confirms acceptance. [Check process exit separately](../principles/failure.md#graceful-shutdown).

**Keep the runtime and required connections alive through the waits.** A `Handle` alone cannot keep the runtime alive. After waiting for async work, pass the same deadline to [`ClientRuntime::shutdown_until`](../../crates/client-dial/src/runtime.rs). The timeout limits the wait for blocking work and gives async tasks no extra time.
