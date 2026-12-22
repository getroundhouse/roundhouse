# Concurrency

1. Who takes responsibility for the work, and when?
2. What does dropping the returned value do?
3. Which work or results survive a reconnect?
4. What does shutdown wait for, and what does completion prove?

## Choose an owner

| The caller needs | Use | Check |
|---|---|---|
| Work useful only to this caller | Await directly. Use [`spawn_owned`](../../crates/client-core/src/runtime.rs) for a separate client task or `JoinSet` for a group. | Keep the handle or set in the parent so dropping it requests cancellation of the children. |
| A read for a view | Let the view hold the reply, as for [`read_part`](../../crates/client-core/src/client/passages.rs). Dropping it requests cancellation. | Reject results from an old connection round [at delivery](../../crates/client-core/src/client/commands.rs). A buffered answer can survive a reconnect. |
| A shared read or subscription | Let each observer leave independently. | Keep the producer alive while other observers need it. |
| An edit that survives the view | Call `.enqueue()` on the command, as in [workspace rename](../../crates/client-core/src/client/titles.rs). | The connection owns one attempt from admission onward. Dropping the reply ends observation. |
| Preparation or follow-up covered by Quit | Register the whole operation with [`AppTasks::submit`](../../crates/client-core/src/runtime.rs). | Dropping the receiver leaves the task running. The task must await the work Quit should cover. |
| Work with a separate lifetime | Use a supervisor or explicitly detach with a reason. | Identify who handles failure and what stops the task, such as a deadline or channel closing. |
| A command handler on a server | Await each step. The runtime [finishes a started command](../../crates/rrpc/README.md#unary-calls) without its caller. | Limit each wait on another process or service. The call's deadline won't end it. |
| A remote job the user can cancel | Send a [cancellation request](../../crates/rrpc-jobs/src/service.rs) for that run. | An observer can leave independently. Confirm cleanup before reporting cancellation. |

**If a replacement read needs the same slot immediately, drop the independent `PendingQuery` before admitting its replacement.** That [releases the local slot](../../crates/rrpc-runtime/src/client.rs) synchronously. Dropping a [scheduled read's reply](../../crates/client-core/src/client/commands.rs) requests cancellation, but the task may still hold the query. Test replacement with [one available slot](../../crates/rrpc-runtime/src/ownership_tests.rs).

**Review each spawn for ownership.** Dropping a GPUI `Task` requests cancellation. Dropping a raw Tokio `JoinHandle` detaches the task. Check what gets dropped when a timeout expires or another branch of `select!` wins.

Workspace rename explicitly detaches its diagnostics task so it can record a timeout even after the view closes. The RPC deadline and connection closure bound the wait.

## When to register before returning

Use an `async fn` when work can start on first poll. Spawning a task only schedules it. Before GPUI polls the view's task, another edit can get ahead of it, Quit can miss it or the view can close.

**Register synchronously if the caller must secure capacity, preserve input order or include the work in an immediate Quit.** Return the observer after registration. For rRPC, `.enqueue()` reserves capacity and order immediately. An admission error means this attempt sent nothing.

- **For ordered calls,** enqueue in sequence on one connection with the same [ordering key](../../crates/rrpc/README.md#ordered-calls). Wait for the first result if the next action depends on success.
- **For one time limit across steps,** set an absolute deadline at submission. Queueing, nested calls and retries all consume that budget. Use `.until(cx.deadline())` for nested calls in an rRPC handler and `timeout_at` for local waits. Preserve earlier limits.

Admitted commands stay on the original connection. After a timeout or disconnect, check the [protocol's retry rules](../principles/protocol.md) before repeating an action. See [call ownership](../decisions/rrpc-call-ownership.md) and the [rRPC reference](../../crates/rrpc/README.md) for cancellation on shared ordered streams.

## Bound queued and active work separately

Use Tokio channels by default. Choose Flume only when it substantially simplifies a requirement, such as [waiting on several blocking inputs with a deadline](../../crates/sound/src/microphone/stream/route.rs). A thread waiting on one queue can usually use Tokio's `blocking_recv`.

- **Use bounded queues by default.** Decide before spawning how to handle a full queue. Wait for space, refuse the request, replace obsolete state or persist work that must survive interruption. Reserve capacity before expensive preparation where practical. A task per send can leave unlimited tasks waiting for space.
- **Limit active work.** Dequeueing frees a slot while processing continues. Use a fixed number of consumers or acquire a semaphore permit before spawning each task. Hold the permit through completion.

## Where work runs

Use the app's [shared Tokio runtime](../decisions/client-runtime.md) for concurrent client work. Pass a `Handle` to code starting tasks outside Tokio. Create Tokio timers inside those tasks. Keep UI state and input on GPUI and respect the [crate boundaries](../principles/layers.md).

Move finite blocking work off the UI thread and async workers with `spawn_blocking`. Once it starts, stopping it requires cooperation from the blocking code. Keep dedicated threads for [thread affinity](../../crates/worker/src/terminals/shell/serving.rs) or [scheduling priority](../../crates/dictation/src/dictation/priority.rs).

## What shutdown waits for

**For ordinary commands, rely on the desktop app's automatic rRPC drain.** Before adding an app task, weigh the [cost of recovery](../principles/failure.md) against delaying Quit. For example, a save that prepares a patch may reach rRPC after the drain has finished. Tracking the whole save lets Quit wait for it within the same deadline.

| Wait | What it includes | What completion means |
|---|---|---|
| [`drain_commands()`](../../crates/rrpc-runtime/src/session.rs) | Outgoing commands outstanding when called. Later commands can start. | Each captured attempt ended. Timeout and disconnect count. |
| [`ServerDrain::begin_shutdown()`](../../crates/rrpc-runtime/src/drain.rs) | Closes admission permanently on all attached servers when called. Waits for exchanges that admitted a command and for their handlers. | Exchanges ended. A peer can abandon a reply. |
| [`Publishers::flush()`](../../crates/rrpc-runtime/src/outbox.rs) | Retained event positions captured on first poll. | Success means the peer acknowledged processing through those positions. |
| [`AppTasks::wait()`](../../crates/client-core/src/runtime.rs) | Tasks registered until the group first empties. It keeps accepting work. | Check results or unsaved state separately. A failed save also finishes. |

**Dropping either command drain leaves the work running.** An outgoing drain can overlap a later snapshot. Repeating `begin_shutdown()` waits for the same work and leaves admission closed.

**Check every [desktop Quit path](../../apps/desktop/tests/ui/quitting_rrpc.rs).** On [Quit and Restart to update](../../apps/desktop/src/app/quitting.rs), start file saves before capturing pending commands. Capture the drains once per Quit on active connections, excluding [activity reports](../../crates/client-core/src/client/application.rs). Wait for the drains and app tasks concurrently.

**Share one [two-second deadline](../../apps/desktop/src/timers.rs) across client saves, drains, app tasks and runtime teardown.** Include drafts and [local saves](../../apps/desktop/src/saving.rs). If the user chooses Keep working, [reset the deadline and cutoff](../../apps/desktop/src/runtime.rs). When an [update requires restarting the local hub](../../apps/desktop/src/app/hub_source/source.rs), the [hub exit check](../../crates/client-core/src/client/lifecycle.rs) has a separate deadline.

[Closing the main window](../../apps/desktop/src/main_window.rs) can start the wait after the view is gone. The native `on_app_quit` hook can run alone. Its wait must progress with the UI thread blocked and the windows gone. [GPUI](../../third_party/gpui/src/app.rs) can end that wait after 200 ms.

**Start [server shutdown](../decisions/rrpc-server-shutdown.md) from the host.** The drain includes the reply from the handler that requested shutdown. The [hub](../../crates/hub/src/run/shutdown.rs) gives all Client 7 peers [one shared second](../../crates/hub/src/incoming/clients.rs) before stopping services. Worker handoff is separate. A successful Stop reply confirms acceptance. [Check process exit separately](../principles/failure.md#graceful-shutdown).

**Keep the runtime and required connections alive through the waits.** A `Handle` alone cannot keep the runtime alive. After waiting for async work, pass the same deadline to [`ClientRuntime::shutdown_until`](../../crates/client-dial/src/runtime.rs). The timeout limits the wait for blocking work and gives async tasks no extra time.
