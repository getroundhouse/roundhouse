# Protocol versions

## Versions

**A break changes a form so the previous version can't read it under the [compatibility rules](protocol.md).** Version the client, worker and provider protocols independently. A break in one leaves the others alone.

**rRPC negotiates one identifier.** The application supplies its protocol name and version. [rRPC](../../crates/rrpc/README.md#connections) appends its wire version, giving identifiers such as `roundhouse/client/7/rrpc/2`. Change the suffix for incompatible framing, encoding or exchange rules. Pin each full identifier in a test so a library change that affects which peers can connect is visible.

- For JSON, advertise the oldest and newest supported versions in the hello. A hello without an oldest version supports only the version it names. Choose the newest common version in the reply. The caller rejects an unsupported choice. *Unconfirmed:* rejecting that reply.
- The hub speaks the current and previous versions, with the [exceptions for version 6](#removing-requests). Clients, workers and providers speak their build's version. Before clients switch versions, ship a hub that also speaks the upcoming version. That hub supports three versions so new clients can reach the preceding build. *Unconfirmed.*
- Send each subscription one representation of each fact, in the negotiated version's form. Advertise a version only when the hub supplies everything its clients read. *Unconfirmed:* when to advertise support.
- Some versions read observations as record fields. Until the observation is known, send an empty field or a stand-in if the field is required. *Unconfirmed.*
- Mark compatibility code with a one-line comment starting with the removal version and explaining why it's needed. `Goes at worker protocol 7` means the code serves protocol 5, which a version 7 hub drops. Find these with `git grep -E "Goes at (client|worker|provider) protocol [0-9]+"`.

## Which versions work together

| Pairing | Compatible change | Break |
|---|---|---|
| Older client, newer hub | Client ignores additions | Hub supports the previous client version until the next break |
| Newer client, older hub | Client hides unsupported features | Works only if the hub already speaks the new version |
| Older worker, newer hub | Works except for terminals below | Hub supports the previous worker version except at the [switch to Worker 7](#removing-requests) |
| Newer worker, older hub after rollback | Works except for [`roundhouse` tools when the hub predates forwarding](../decisions/hub-serves-roundhouse-tools.md) | Incompatible |

A break can follow another as soon as needed. A peer two breaks behind is incompatible. A client reports the mismatch. At startup the hub stops incompatible workers and their agents.

**Automatic updates preserve running workers.** The updater uses the incoming hub’s supported worker versions to choose a release that can continue every worker the outgoing hub leaves running. The [switch from Worker 6 to Worker 7](#removing-requests) is a one-time exception. The [database floor](state.md#the-database) applies independently.

**Updates cross one break at a time.** The [outgoing app retires its local hub](../decisions/desktop-update-handoff.md) while the two can still communicate. A compatible worker stays until its workspace is idle, then the hub replaces it with one from its build. See [merging](../standards/merging.md) for the releases required between breaks.

## Forms that survive every break

- Preserve hellos, refusals and the `Unsupported` error. Only add optional fields older peers ignore. A JSON Hello refusal names the hub release and supported range. A hub omitting both predates that information. Hub management requires a shared application protocol.
- Published hubs expect `roundhoused --version` to print `roundhoused <version>`. Ship the hub and worker together in `Roundhouse Hub.app` on macOS and as `roundhoused` and `roundhouse-worker` on Linux. Keep `roundhoused` and its version line for the single worker in the sandbox archive. Keep `roundhouse hub place` argument-free, with its destination set by the environment. *Unconfirmed.*

`crates/protocol/tests/compatibility/` pins the wire forms. The daemon and CLI tests pin the update commands.

## Removing requests

**Removing a request requires a break except in the cases below.**

**Client 6 and Worker 6.** As each operation moves to version 7 of its protocol, remove its version 6 JSON request and fallback. These temporary exceptions leave the provider protocol unchanged.

**At the switch to Worker 7**, the hub drops support for Worker 6. Keep legacy connection admission and the version handshake so the hub can recognize incompatible workers and stop them and their agents at startup. This one upgrade can interrupt running work.

**First Worker 7 release only.** Publish 6–7 in the update feed so installed updaters can select this release. The hub negotiates only 7. Before the next release, remove the [feed override](../../crates/update-feed/src/floor.rs) and resume publishing the range the hub speaks. Keep the original full package and its metadata available for later upgrades from Worker 6.

**Raw terminal bytes.** The requests for raw terminal bytes were removed without a break to keep Ghostty out of clients. Supported clients and hubs use rows. A protocol 5 worker from before rows has no terminal with this hub until replacement.
