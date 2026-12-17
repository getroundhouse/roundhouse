# A paired device recognizes its nearby hub with a separate discovery key

**Status** Shared-network discovery is built. Peer-to-peer Wi-Fi and offline help are not built.
**First recorded** 2026-12-15.

A paired client can find its hub on a shared network without a relay. Someone who knows the hub's public key, including a revoked device, must not be able to match fresh Roundhouse discovery tags using that key alone.

The client already knows which hub it wants. Give its iroh endpoint an address lookup that returns candidate addresses for that hub. Keep the [existing handshake and admission checks](clients-dial-the-hub.md) on every path. An announcement can be copied or replayed. It grants no access.

Use the same DNS-SD records over mDNS on every shared network. macOS and iOS use Bonjour. Windows, Linux and the Android build of the client library use `mdns-sd` in Rust. Both providers check the temporary service name against the advertised port.

## What the devices keep

After successful pairing, each end derives the same discovery key from the iroh connection's TLS exporter. Each pairing gets a separate key. See [where each device stores it](../guide/reference/where-data-is-kept.md).

Replace all service names every five minutes, when iroh reports an address or relay change, and when discovery keys change. If a network switch changes neither address nor relay, the same name can appear on both networks until the next rotation. Revocation withdraws that device's name. Forgetting a hub removes its discovery key from the client.

## Enrollment and key repair

Once the hub admits a paired device, the two can establish or repair their discovery key without holding up other work. A device with a saved key sends a check derived from that key and the current connection. This lets the hub compare the keys without exposing a stable identifier.

Matching keys stay in place. If either copy is missing or the checks disagree, both devices derive a new key from the authenticated connection. The client saves it only after the hub confirms its write.

A [credential store](device-key-in-the-system-store.md) error reaches the caller. A failed read never authorizes replacement. If a write fails or the reply is lost, the next connection makes a fresh check.

## Offline help

The hub reports support for shared-network discovery and peer-to-peer Wi-Fi separately. A client can ask which methods the hub supports without enrolling. Keep the latest report with the pairing and discard it when the pairing changes. A hub's name, operating system and current route cannot tell the phone which methods it can use.

## Chosen over

- **Publish the hub's iroh key.** Stock mDNS lookup would give nearby listeners a stable identifier across networks.
- **Rotate a hash of the public key.** Anyone who learns it could match current and past announcements.
- **Hide the app's presence.** A manual discovery window would require someone at the hub. Reversing DNS-SD roles can still reveal the service in browse queries.
- **Hide the identity from active connections.** [Iroh's handshake](https://www.iroh.computer/blog/blinded-address-lookup) can reveal the public key before the client check. Preventing that would affect every way to reach the hub.

## What it costs

Both ends store a secret per pairing. A listener may still see the service type, network hostname, addresses, port and number of pairings. This choice covers recognition from the discovery tags alone.
