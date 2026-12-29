# What a call promises

**A call's type says what the caller can count on.** Use [Client 7](../../crates/protocol/src/client/v7.rs) and [Worker 7](../../crates/protocol/src/worker/v7.rs) for new calls. Keep storage-only fields in the hub. A [policy test](../../tools/policy/tests/policy/client_six.rs) blocks new Client 6 calls and settings.

**Use [typed rRPC calls](../../crates/client-core/src/link/mod.rs) as soon as the connection authenticates.** Wait for the legacy records feed to catch up only when the operation needs those records.

| The caller needs | Declare |
|---|---|
| One read | `Query<T>` |
| One attempt at an action | `Command<T>` |
| One result that can span pages | `Snapshot<S>` |
| The current value as it changes | `State<S, U>` |
| A live view into part of a larger history | `Live<S, U>` |
| Individual reports to act on in order | `Events<E, P>` |

**Dropping an independent query requests cancellation.** Once the connection [admits a command](../decisions/rrpc-call-ownership.md), dropping the reply only ends the caller's wait. The connection continues that attempt.

## Subscriptions

- **Subscribe to what the app needs kept current.** The subscription tells the hub what to refresh. Apps never poll or separately report what's on screen. The hub shares the work across clients and can stop when the last subscriber leaves.
- **Subscribe separately to items that come and go independently.** Give each distinct issue or pull request in sight one subscription, so scrolling past one chip leaves the others open. [Group the facts a view needs together](../decisions/subscription-per-view.md), even across kinds of state.
- **Can a fresh snapshot bring the reader up to date?** If so, use `State` or `Live`. On reconnect, rRPC [replaces the whole value](../../crates/rrpc/README.md#recovery). For `Events`, choose a [processing policy](../../crates/rrpc/README.md#processing-events) according to whether the reader can tolerate gaps or repeats.
- **Send small things whole.** For anything too large, send a summary and let the app fetch the detail it shows.

**Before a connection is ready, wait for the [state the app needs from the start](../../crates/client-core/src/client/feed/required.rs).** That could be something it can't work without, or something that would visibly change the layout by arriving late. Let everything else load as it's needed, since a timeout in any required subscription fails the connection.

**In the hub, tie refresh work to the subscription.** When the hub needs to poll or watch something on a subscriber's behalf, have the subscription hold the [`Following`](../../crates/hub/src/hub/followers/list.rs) returned by `Hub::follow` until it closes. Listening for changes alone won't make the hub check GitHub.

**On reconnect, trust the [first complete list](../../crates/client-core/src/records/by_revision/tests.rs) for each subscription's scope.** It replaces records and observations from the old connection even if restoring a backup took the hub from revision 100 back to 80. Keep newer changes already received on the new connection, including removals. Ignore [late messages from the old connection](../../crates/client-core/src/client/feed/tests.rs).

## Creating records

**Strongly prefer client-generated IDs.** The app can then use one ID from the moment it shows a pending item through every update. The hub chooses IDs for things it creates itself, such as the instance that runs a workspace.

**Check that the hub accepts the ID before relying on it.** Older hubs ignore a client's chosen workspace ID. Wait for their record before showing the workspace.

**A workspace ID names the workspace.** The [request ID](../../crates/protocol/src/client/new_workspace.rs) lets the hub recognize a repeat. A different request claiming the same workspace ID is a conflict.

## Mutations

- **If a change depends on what the caller read, use a [conditional write](state.md#conditional-writes).** Send the revision or value the change depends on so the hub can check it as it writes.
- **Return only what the caller needs next.** Usually success or refusal is enough. Return an ID if the hub chose it and the caller needs it.
- **Keep updated records out of command replies unless there's a compelling reason.** Another edit can arrive before the reply. Read current state from a subscription or a fresh query.
- **Say in the type that the hub can refuse.** Use `Command<Result<T, Refusal>>`, and keep `rrpc::Error` for calls that failed. Callers match the refusal, and only people read its message.
- **A timeout or disconnect leaves the outcome unknown.** Check what happened before trying again.
- **Confirm only what the peer knows.** The hub can say it queued a prompt. It can't say yet that the agent took it.
- **The person decides whether to retry.** Never replay terminal input automatically. Retry other commands automatically only when the receiver can recognize the repeat and avoid repeating its effects, as with a prompt's `client_msg_id`.

## Peers on different builds

- **Each message has one serialized form.** *Kept by* the [compatibility tests](../../crates/protocol/tests/compatibility/), which pin it.
- **A new field is optional**, so an older peer's message still reads.
- **Never act on an unknown value.** Skip it, refuse it or show it neutrally. Don't compare it either, since two different unknowns look equal.
- **A peer that doesn't know a request answers `Unsupported` and stays connected.** The caller hides the feature.
