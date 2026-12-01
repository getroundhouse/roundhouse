# Every client dials its hub over iroh, and the hub admits it by its key

**Status:** Decided, and built in part: the hub admits a client on its machine by its key on its loopback endpoint, beside its socket. No app dials it yet, and a paired device still uses TLS with a token.
**First recorded:** 2026-11-30.

A client reaches a hub only over iroh, on the hub's machine or anywhere else, as a worker does. The desktop app, the CLI and the iPhone app each have a key of their own. iroh's handshake makes both ends prove their key, so the hub knows which client dialed it before any stream opens. The hub admits a client whose key is on its list of clients, and refuses any other in the handshake. A key reaches the list in one of two ways:
- **A client on the hub's machine** writes its public key to a file in the hub's data directory. Only the hub's user can write there, so being listed proves that the client is the hub's user.
- **A phone or another computer** sends its public key when it pairs, with the single-use link from `roundhouse phone pair`. Revoking a device takes its key off the list and closes its connections.

The hub keeps only public keys, so a copy of its data directory or its database opens nothing. A client's secret key stays where it is: in the Keychain on a phone, and in a file only its user can read on a computer.

**Decided by the owner, 2026-11-30: a client on the hub's machine dials the hub's loopback endpoint.** That's the endpoint local workers dial, with no relay, and the client finds it, and the hub's key, through the address file the hub writes each time it binds that endpoint. So it never needs the internet. A client on another machine dials the hub by its key through a relay, as `workers-dial-the-hub.md` says, and iroh moves it to a direct path once one forms.

What a client of another version needs to ask after, stop or restart the hub, `hub_status`, `hub_shutdown` and `hub_restart`, stays the same across every protocol break.

## Chosen over

- **The local socket on the hub's machine, and iroh only for other machines.** Two transports, each with its own way to admit a client, and the one tested most wouldn't be the one a phone uses.
- **TLS over TCP to a port the hub listens on,** which is what's built for a paired device. It needs a route to the hub, so a phone away from the hub's network needs a VPN, or a relay of our own.
- **A token the hub gives each client, sent after the connection opens.** The hub would keep a secret for each client, and would have to read one before it could refuse anyone.

## What it costs

- A client sends its data through QUIC's encryption even on the hub's own machine, which moved 50 to 70 MB/s in tests, where a Unix socket moves gigabytes.
- Each run of the CLI binds an endpoint and does a handshake before its command.
- The iPhone app grows by about 8 MB stripped, or 3 MB compressed, with tokio and iroh in it and iroh's port mapping left out.
- A phone with no direct path to its hub is only as fast as its relay. n0's public relays carried 0.09 MB/s in tests, and a relay of our own 53 MB/s, so a usable fallback needs a relay that isn't n0's.
