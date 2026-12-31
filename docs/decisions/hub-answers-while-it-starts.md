# The hub answers clients while it starts

**Status** Decided on 2026-12-29.

A hub can spend minutes updating a large database before it can serve anyone. It listens before it opens the database. A listed device connects over the normal client protocol and can use one service, [`HubStartup`](../../crates/protocol/src/client/startup.rs), which says what the hub is doing, the percentage of an update that's done, or why the hub can't start. Every other call gets `Unavailable`. Once the hub is ready it serves the rest [on the same connection](../../crates/rrpc/README.md#connections).

The client asks for the hub's status first, as it always has. Only a refusal makes it follow the start, so connecting to a running hub costs nothing extra.

The hub checks a device against its list of keys in the handshake. That list is a file, so the check doesn't wait for the database.

## Chosen over

- **A separate protocol for a starting hub.** Every later version would have to keep it working, and clients would need a second connection once the hub is ready. [Permanent management messages](desktop-update-handoff.md) were turned down for the same reason.
- **Holding calls until the hub is ready.** A command could run after its caller had given up on it.
- **A longer wait before the client gives up.** Nobody could tell a slow update from a hub that's stuck.

## What it costs

- An app from before this that connects during an update is refused. It keeps trying a paired hub until it's ready. For the hub on its own computer it shows an error until someone chooses **Try again**.
- A migration that takes long has to report its progress. One that doesn't leaves the percentage still.
- A hub that can't start stays for three seconds to say why. A paired device that's between attempts can miss it.
