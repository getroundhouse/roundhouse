# Changing a protocol

The client, worker and provider protocols follow the same [version rules](versions.md).

## Queries and commands

**Declare each [rRPC call](../../crates/rrpc/README.md#unary-calls) by intent.** The method determines [who owns the attempt](../decisions/rrpc-call-ownership.md).

- Use `Query<T>` for a read. The caller owns the query. Dropping an independent query cancels it locally.
- Use `Command<T>` for an action. At admission the connection takes responsibility for a single attempt. Dropping the reply stops only the caller's wait.

## Mutations

**Send a mutation once by default.** If it times out or disconnects, it may still take effect. Show the current state and let the person decide whether to try again. For a rename, the subscription shows the current name. Repeating the rename automatically could overwrite a later edit. Never replay terminal input.

**Retry only when another attempt helps and the application can make it safe.** Check whether an existing ID or revision suffices. For example, the hub uses `client_msg_id` to recognize a prompt it already queued or recorded in that session.

**Each peer confirms only what it knows.** The hub can confirm it queued a prompt before the agent takes it. Later outcomes arrive through records and events.

See the [rRPC examples](../../crates/rrpc/examples/print-shop/README.md#commands) for renames, conditional writes and caller-chosen IDs.

## JSON changes that need no new version

**A message has one serde form in `protocol`.** Changes affect both the wire and SQLite. Check compatibility with stored rows as well as older peers.

### Fields and variants

- Add fields as `Option` or with `#[serde(default)]` so older data still reads.
- Once every supported peer sends a field and every stored row has it, keep a default only if absence has a valid meaning. Otherwise require it. A required field can only be removed at a break. *Unconfirmed.*
- Stop sending a field only when every version the hub speaks can read the form without it. *Unconfirmed.*
- Give data enums `#[serde(other)] Unknown` so a new variant doesn't invalidate a frame. Envelopes such as `HubFrame` and `ClientResponse` have no fallback. Only a new request can elicit a new response type.
- Skip, reject or display an unknown value neutrally. Never panic or forward it for action. Check that both operands are known before comparing them, since distinct unknowns compare equal. *Not built:* an unknown approval mode can launch with full access, and a new workspace's first chat compares unchecked efforts.

### Requests and replies

**New requests need no version bump.** A hub, worker or provider returns `ErrorCode::Unsupported` for an unrecognized or undecodable request and keeps the connection open. Clients use `is_unsupported()` to hide or disable the feature. The hub can omit the operation or pass the error back. Avoid capability lists until needed.

Fail an unreadable reply's request immediately. Otherwise the caller can wait until disconnection. *Unconfirmed.*

A deletion replies with the last record for compatibility. The feed reports its removal. Clients keep the newer revision regardless of arrival order. On retry or follow, `NotFound` means the record is gone and needs no error message. *Unconfirmed.*

When clients of the same version read different forms, indicate the desired form in a request field older hubs ignore. Send one form per subscription.
