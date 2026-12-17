# QR codes and nearby selection lead to the same pairing

**Decided 2026-12-16.** QR codes and links remain the way to pair. The nearby picker is not built.

A phone can get an invitation from a QR code or a link. A nearby picker can get the same information after both devices confirm the match. Only advertise an offer while the hub is open for pairing. Keep the one-use code and permanent identifiers out of the advertisement.

**Complete every invitation the same way.** The phone checks the hub's key. The hub checks the invitation and admits the device key proved by the connection. Keep the hub's key and any relay address even when the first connection was local. Establish a [private discovery key](nearby-discovery.md) for the pair. Revocation and subsequent connections work the same way however the invitation arrived.

**Keep browsing for offers separate from finding a known hub.** A first-time picker can browse for offers over mDNS. It has no trusted key to give iroh's address lookup. A paired device already has that key and needs fresh addresses. Both can use the same platform DNS-SD implementation.

If we later let someone type a DNS name, it could point them to a hub offering to pair. They would still need to confirm the match and get an invitation.

## Chosen over

- **An always-visible list of hubs.** A nearby listener could identify a hub even when nobody was pairing.
- **A separate kind of local pairing.** A phone paired at home should still reach the hub over cellular when a relay is available. A second admission path would also need its own expiry and revocation checks.
