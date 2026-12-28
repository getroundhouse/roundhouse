# Changing a protocol

The client, worker and provider protocols follow the same [version rules](versions.md).

## Queries and commands

**Use [Worker 7](../../crates/protocol/src/worker/v7.rs) for worker calls and [Client 7](../../crates/protocol/src/client/v7.rs) for new client calls and data.** Keep storage-only fields in the hub. Client 6 is frozen, including optional fields on `HubSettings`. When migrating a call, [remove its JSON request and fallback](versions.md#removing-requests) and delete its [listed name](../../tools/policy/tests/policy/client_six.txt).

For a [single call](../decisions/rrpc-call-ownership.md), use `Query<T>` for a read and `Command<T>` for an action. Dropping an independent query cancels it locally. The connection owns one admitted command attempt even if the caller leaves.

## Subscriptions

**Can a reader that falls behind catch up with a fresh snapshot?** Both `State` and `Live` [recover this way](../../crates/rrpc/README.md#recovery). Use `Events` when the consumer acts on individual events.

| The caller needs | Declare | Example |
|---|---|---|
| One result that can span pages | `Snapshot<S>` | [Find matches](../../crates/protocol/src/client/transcripts.rs) |
| The current value as it changes | `State<S, U>` | [Project list](../../crates/protocol/src/client/projects.rs) |
| A live view into part of a larger history | `Live<S, U>` | [Transcript window](../../crates/protocol/src/client/transcripts.rs) |
| Individual events in order | `Events<E, P>` | [Record each printed page](../../crates/rrpc/examples/print-shop/tests/consumer/recovery.rs) |

For `Events`, [choose a processing policy](../../crates/rrpc/examples/print-shop/README.md#events-and-recovery) based on whether the consumer can tolerate gaps or repeats.

## Mutations

**If the hub can decline an edit, use `Command<Result<T, Refusal>>`.** Give each refusal a message with `Display`. For a simple acknowledgement use [`Result<(), Refusal>`](../../crates/protocol/src/client/machines.rs) or just `()` if the hub always accepts. Reserve `rrpc::Error` for call failures. A timeout or disconnect leaves the outcome uncertain.

**Return what the caller needs for the next step.** A created ID lets the caller reveal the item. If an edit can require confirmation, let `T` distinguish `Applied` from `NeedsConfirmation`.

**Confirm only what the peer knows.** The hub can acknowledge queuing a prompt before the agent takes it. Read current values from a subscription or fresh query. A newer edit may precede the reply.

**Let the person decide whether to retry.** Replaying a rename could overwrite a later edit. Never replay terminal input. Retry automatically only with a reason and a [safe protocol](../../crates/rrpc/examples/print-shop/README.md#commands). For example, `client_msg_id` identifies a prompt already queued or recorded in that session.

## JSON changes that need no new version

**Keep one serde form per message in `protocol`.** For types shared with SQLite, check stored rows as well as older peers.

### Fields and variants

- Where the protocol allows new fields, use `Option` or `#[serde(default)]` so older data still reads.
- Once every supported peer sends a field and every stored row has it, keep a default only if absence has a valid meaning. Otherwise require it. A required field can only be removed at a break. *Unconfirmed.*
- Stop sending a field only when every version the hub speaks can read the form without it. *Unconfirmed.*
- Give data enums `#[serde(other)] Unknown` so a new variant doesn't invalidate a frame. Envelopes such as `HubFrame` and `ClientResponse` have no fallback. Only a new request can elicit a new response type.
- Skip, reject or display an unknown value neutrally. Never panic or forward it for action. Check that both operands are known before comparing them, since distinct unknowns compare equal. *Not built:* an unknown approval mode can launch with full access, and a new workspace's first chat compares unchecked efforts.

### Requests and replies

**An additional provider JSON request needs no version bump.** Peers return `ErrorCode::Unsupported` for an unknown or undecodable request and keep the connection open. Use `is_unsupported()` to hide or disable the feature. The hub can omit the operation or pass the error back. Avoid capability lists until needed.

Fail an unreadable reply's request immediately. Otherwise the caller can wait until disconnection. *Unconfirmed.*

A deletion replies with the last record for compatibility. The feed reports its removal. Clients keep the newer revision regardless of arrival order. On retry or follow, `NotFound` means the record is gone and needs no error message. *Unconfirmed.*

When clients of the same version read different forms, indicate the desired form in a request field older hubs ignore. Send one form per subscription.
