# Changing a protocol

The client, worker and provider protocols follow the same [version rules](versions.md).

## Changes that need no new version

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

**Make mutations safe to retry.** They must be idempotent or carry a sender-chosen ID that the receiver records once, such as `client_msg_id`. Workers resend unanswered requests to a replacement hub. Never replay terminal input. *Not built:* cancellation and rerunning setup lack IDs.

Replies report only what the hub has recorded. Later outcomes arrive through records and events.

A deletion replies with the last record for compatibility. The feed reports its removal. Clients keep the newer revision regardless of arrival order. On retry or follow, `NotFound` means the record is gone and needs no error message. *Unconfirmed.*

When clients of the same version read different forms, indicate the desired form in a request field older hubs ignore. Send one form per subscription.
