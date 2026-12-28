# A hub's public address uses a separate iroh endpoint and key

**Status:** Decided, and built. Nothing in the app turns a public address on.
**First recorded:** 2026-12-27, in #4559.

**Turning on public HTTPS doesn't make the endpoint that clients and workers dial any easier to find.** Assume anyone can learn that endpoint's public key. The [client list](clients-dial-the-hub.md) and a [worker's ticket](workers-dial-the-hub.md) keep strangers out, even ones who have the key. Even so, Roundhouse doesn't publish it, or anything that links it to the hub's [public HTTPS name](hub-public-name.md).

DNS gives an iroh key to anyone who has the name, and public certificate logs list every name. So the name leads to a separate endpoint:

- **Its key is only for the public address.** The hub keeps it with the name's key and the certificate.
- **It speaks only the gateway's protocol,** and limits connections, streams and memory. A stranger can't use up what clients and workers need, or reach the code that pairs and admits them.
- **It's reached only through the relay.** An iroh endpoint tells whoever dials it the machine's IP addresses, and shows its key to whoever starts a handshake. If the public endpoint had an IP address to tell, a stranger could scan that machine's ports, find the main endpoint and get its key.
- **Nothing served at the public name gives the main key.**
- **It exists only while the address is on.** Turning the address off closes the endpoint at once and deletes its DNS records. The hub can replace the endpoint's key without changing its name or pairing any device again.
- **The code that runs it is never given the main key.** `hub-public` can't depend on `hub-endpoint`, which a policy test checks.

## Chosen over

- **Another ALPN on the main endpoint.** It would save a relay connection. But the main key would be public for good. Turning the address off couldn't take it back, and a new key would mean pairing every device again. Pairing and worker connections would also need limits that hold against strangers.
- **A separate endpoint with IP sockets.** The gateway could connect directly, without the relay's limits. But in a test, someone who dialed with only the key had the machine's IP address within half a second.
- **A separate endpoint that admits only the gateway's key.** Every hub would have to learn each new gateway's key.

## What it costs

- **One more relay connection** on a hub whose address is on.
- **All public traffic goes through the relay,** within its limit for each client. That's plenty for the small files AWS reads. Previews may need more.
- **Roundhouse can still link the two.** Both endpoints connect to its relay from the same IP address.
- **Someone who already has both keys can guess that they belong together,** since the endpoints come and go at the same time.
