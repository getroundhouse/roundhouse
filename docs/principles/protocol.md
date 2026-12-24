# Changing a protocol

The client, worker and provider protocols follow the same [version rules](versions.md).

## Queries and commands

**Add client calls to [Client 7](../../crates/protocol/src/client/v7.rs) as typed rRPC services.** Client 6 is frozen. When migrating a call, [remove the JSON request and fallback](versions.md#removing-requests) and delete its [listed name](../../tools/policy/tests/policy/client_six.txt).

Choose [who owns the attempt](../decisions/rrpc-call-ownership.md) by intent.

- Use `Query<T>` for one read. Dropping an independent query cancels it locally.
- Use a [subscription](../../crates/rrpc/README.md#subscriptions) for live state or a paged snapshot.
- Use `Command<T>` for an action. The connection owns one admitted attempt even if the caller leaves.

## Mutations

**An edit returns [`()` or `Result<(), Refusal>`](../../crates/protocol/src/client/machines.rs).** Give the refusal a message with `Display`. Return extra facts only when the caller needs them, such as a created ID or a committed revision. A subscription or fresh query supplies the current value. A newer edit may arrive before the reply.

**Confirm only what the peer knows.** The hub can acknowledge queuing a prompt before the agent takes it. A refusal means the hub declined. An rRPC timeout or disconnect leaves the outcome uncertain.

**Let the person decide whether to retry.** Replaying a rename could overwrite a later edit. Never replay terminal input. Retry automatically only with a reason and a [safe protocol](../../crates/rrpc/examples/print-shop/README.md#commands). For example, `client_msg_id` identifies a prompt already queued or recorded in that session.

## JSON changes that need no new version

**A message has one serde form in `protocol`.** Changes affect both the wire and SQLite. Check compatibility with stored rows as well as older peers.

### Fields and variants

- Add fields as `Option` or with `#[serde(default)]` so older data still reads.
- Once every supported peer sends a field and every stored row has it, keep a default only if absence has a valid meaning. Otherwise require it. A required field can only be removed at a break. *Unconfirmed.*
- Stop sending a field only when every version the hub speaks can read the form without it. *Unconfirmed.*
- Give data enums `#[serde(other)] Unknown` so a new variant doesn't invalidate a frame. Envelopes such as `HubFrame` and `ClientResponse` have no fallback. Only a new request can elicit a new response type.
- Skip, reject or display an unknown value neutrally. Never panic or forward it for action. Check that both operands are known before comparing them, since distinct unknowns compare equal. *Not built:* an unknown approval mode can launch with full access, and a new workspace's first chat compares unchecked efforts.

### Requests and replies

**An additional worker or provider JSON request needs no version bump.** Peers return `ErrorCode::Unsupported` for an unknown or undecodable request and keep the connection open. Use `is_unsupported()` to hide or disable the feature. The hub can omit the operation or pass the error back. Avoid capability lists until needed.

Fail an unreadable reply's request immediately. Otherwise the caller can wait until disconnection. *Unconfirmed.*

A deletion replies with the last record for compatibility. The feed reports its removal. Clients keep the newer revision regardless of arrival order. On retry or follow, `NotFound` means the record is gone and needs no error message. *Unconfirmed.*

When clients of the same version read different forms, indicate the desired form in a request field older hubs ignore. Send one form per subscription.
