# Every client dials its hub over iroh, and the hub admits it by its key

**Status:** Decided, and built. The hub's socket and named pipe went on 2026-12-05, as the owner decided, so a client or hub from before the client endpoint can't reach the other. Where each app keeps its key is in [`device-key-in-the-system-store.md`](device-key-in-the-system-store.md).
**First recorded:** 2026-11-30.

A client reaches a hub only over iroh, on the hub's machine or anywhere else, as a worker does. iroh's handshake makes both ends prove their key, so the hub knows which client dialed it before any stream opens. The hub admits a client whose key is on its list of clients, `authorized-clients`, and refuses any other in the handshake, on either of its endpoints. A key reaches the list in one of two ways:
- **A client on the hub's machine** writes its public key to the file in the hub's data directory. Only the hub's user can write there, so being listed proves that the client is the hub's user.
- **A phone or another computer** sends its public key when it pairs, with the single-use code in the link from `roundhouse device pair`, on a separate ALPN, and the hub lists it. Revoking a device takes its line off the list and closes its connections at once.

The client list holds public keys. A separate [discovery key](nearby-discovery.md) lets a paired device recognize the hub's announcements. Only the client holds its private identity key. The apps use the system credential store and the command line uses a file only its user can read.

**Decided by the owner, 2026-11-30: a client on the hub's machine dials the hub's loopback endpoint.** That's the endpoint local workers dial, with no relay, and the client finds it through the address file the hub writes each time it binds that endpoint, so it never needs the internet. A paired client dials the hub by its key. It can use an address found on the shared network or the hub's relay. If it connects through the relay, iroh can move it to a direct path once one forms.

**Decided by the owner, 2026-12-01: a paired device is a client like one on the hub's machine, listed in the same file, with the same rights.** It can stop, restart and update the hub, and pair and revoke devices.

What a client of another version needs to ask after, stop or restart the hub, `hub_status`, `hub_shutdown` and `hub_restart`, stays the same across every protocol break.

## Chosen over

- **The local socket on the hub's machine, and iroh only for other machines.** Two ways to admit a client, and the one tested most wouldn't be a phone's.
- **TLS over TCP to a port the hub listens on.** A phone away from the hub's network needs a VPN.
- **A token the hub gives each client, sent after the connection opens.** The hub would keep a secret for each client, and read one before it could refuse anyone.

## What it costs

- A client on the hub's machine moves 50 to 70 MB/s through QUIC's encryption, where a Unix socket moves gigabytes.
- Each run of the CLI binds an endpoint and does a handshake before its command.
- The iPhone app grows by about 8 MB stripped, or 3 MB compressed, with tokio and iroh in it and iroh's port mapping left out.
- A phone with no direct path is only as fast as its relay: n0's carried 0.09 MB/s in tests, and one we ran 53 MB/s.
