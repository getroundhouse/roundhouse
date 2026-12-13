# Protocol versions

## Versions

**A break changes a form so the previous version can't read it under the [compatibility rules](protocol.md).** Version the client, worker and provider protocols independently. A break in one leaves the others alone.

- Advertise the oldest and newest supported versions in the hello. A hello without an oldest version supports only the version it names. Choose the newest common version in the reply. The caller rejects an unsupported choice. *Unconfirmed:* rejecting that reply.
- The hub speaks the current and previous versions. Clients, workers and providers speak their build's version. Before clients switch versions, ship a hub that also speaks the upcoming version. That hub supports three versions so new clients can reach the preceding build. *Unconfirmed.*
- Send each subscription one representation of each fact, in the negotiated version's form. Advertise a version only when the hub supplies everything its clients read. *Unconfirmed:* when to advertise support.
- Some versions read observations as record fields. Until the observation is known, send an empty field or a stand-in if the field is required. *Unconfirmed.*
- Mark compatibility code with a one-line comment starting with the removal version and explaining why it's needed. `Goes at worker protocol 7` means the code serves protocol 5, which a version 7 hub drops. Find these with `git grep -E "Goes at (client|worker|provider) protocol [0-9]+"`.

## Which versions work together

| Pairing | Compatible change | Break |
|---|---|---|
| Older client, newer hub | Client ignores additions | Hub supports the previous client version until the next break |
| Newer client, older hub | Client hides unsupported features | Only works if the hub already speaks the new version. The desktop app replaces an incompatible local hub it started |
| Older worker, newer hub | Works except for terminals below | Hub supports the previous worker version |
| Newer worker, older hub after rollback | Works except for [`roundhouse` tools when the hub predates forwarding](../decisions/hub-serves-roundhouse-tools.md) | Incompatible |

A break can follow another as soon as needed. A peer two breaks behind is incompatible. A client reports the mismatch. At startup the hub stops incompatible workers and their agents.

**Updates cross one break at a time.** The app updates with the hub it starts. A compatible worker stays until its workspace is idle, then the hub replaces it with one from its build. See [merging](../standards/merging.md) for the releases required between breaks.

## Forms that survive every break

Even incompatible builds must be able to identify, stop and update a hub.

- Preserve hellos, refusals, `hub_status`, `hub_shutdown`, `hub_restart` and the `Unsupported` error. Only optional fields older peers ignore may be added. The three hub requests work without a hello. A refusal names the hub release and supported range. A hub omitting both predates that information.
- Published hubs expect `roundhoused --version` to print `roundhoused <version>`. At the archive root, ship `Roundhouse Hub.app` containing the daemon on macOS and `roundhoused` elsewhere. Keep `roundhouse hub place` argument-free, with its destination set by the environment. *Unconfirmed.*

`crates/protocol/tests/compatibility/` pins the wire forms. The daemon and CLI tests pin the update commands.

## Terminals, the one exception

The requests for raw terminal bytes were removed without a break to keep Ghostty out of clients. Supported clients and hubs use rows. A protocol 5 worker from before rows has no terminal with this hub until replacement. No other request may be removed without a break.
