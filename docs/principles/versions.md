# Protocol versions

**A change is compatible only if existing peers can still use the protocol correctly.** Removing a request is a break. Changing what success promises can break a caller even when it can read every message. See [peers on different builds](protocol.md#peers-on-different-builds).

Version the client, worker and provider protocols independently. A change to [rRPC's wire format](../../crates/rrpc/README.md#connections) can affect all three. [Pin the full identifier](../../crates/protocol/src/dialing/tests.rs), including the wire version, so a library change that prevents connections is visible.

## Which versions work together

**Keep backward compatibility [in the hub](../decisions/hub-speaks-previous-version.md).** The hub normally speaks the current and previous versions of each protocol. Clients, workers and providers each speak their build's version.

**Clients and hubs can switch versions in the same release.** A person who updates a phone first may need to update the hub before reconnecting. [Tell them which side needs updating](../../crates/client-ui/src/needs_updating.rs). Keep [hellos, refusals and `Unsupported`](../../crates/protocol/tests/compatibility/) readable across breaks.

| Pairing | After a compatible change | After a break |
|---|---|---|
| Older client or worker, newer hub | Works | Works until the next break |
| Newer client, older hub | The client hides what the hub lacks | Update the hub if it lacks the new protocol |
| Newer worker, older hub | Works | Incompatible |

**Say when compatibility code goes.** Start its comment with the version that removes it, such as `Goes at client protocol 8`, and explain why it's needed.

## Updates

**Every installed release must have a working path to upgrade.** Keep the feeds, packages and [installation commands](../../crates/hub/src/hub/updates/placing.rs) usable by the releases that depend on them. [Retain each required intermediate release](../../tools/publish/src/release/tests/promote.rs) even after newer ones ship.

- **Preserve running work across automatic updates.** Cross one worker protocol break at a time. The [updater](../../crates/update-feed/src/feed.rs) must choose a hub that can continue the workers left running and [migrate the database](state.md#the-database).
- **Hand off the local hub while the app can still talk to it.** The [outgoing desktop app](../decisions/desktop-update-handoff.md) retires its on-demand hub before installing the update. The new app may speak a different protocol.

## Exceptions

**The switch to Worker 7 can interrupt running work.** This one-time migration to rRPC drops Worker 6 immediately. The hub [recognizes older workers](../../crates/protocol/src/dialing/worker.rs) so it can stop them and their agents.

**During the Client 7 migration**, clients can [open a Client 6 connection alongside Client 7](../../crates/client-dial/src/channel.rs). Remove each Client 6 request as it moves to Client 7.
