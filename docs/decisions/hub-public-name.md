# A hub gets a public HTTPS name through a gateway that can't read its traffic

**Status:** Decided. Partly built.
**First recorded:** 2026-12-26.

A hub behind NAT can answer HTTPS at a public name while its machine is awake. The name is off until a person turns it on, in the hub's **Roundhouse Link** settings. [AWS access](aws-trusts-the-hub.md) comes first and serves two small public files. MCP clients and previews can follow.

The gateway accepts TCP on port 443 and reads the hostname from the TLS handshake. It looks up which iroh key answers for that name, dials the hub over iroh and copies bytes both ways. TLS ends at the hub.

**The name is the hash of a key the hub keeps only for its name.** It's a post-quantum ML-DSA key. The hub uses it to sign a request that gives an iroh key and asks for a certificate. A function in Roundhouse's AWS account checks the signature, puts the iroh key in DNS and answers Let's Encrypt's DNS challenge. So the iroh key can change while the name stays, and breaking the iroh key isn't enough to get a certificate.

The certificate's private key never leaves the hub. CAA records refuse web challenges and other accounts, so breaking into the gateway isn't enough either.

**Roundhouse keeps little:** a hub's DNS records until the name is off, its last certificate order for good, and, to prevent abuse, each connection's time, IP address, hub and data used for 7 days.

Hubs' names are on a different domain from the site, the relays and app updates. A block on hubs then leaves those working.

## Chosen over

- **The iroh key as the name.** The gateway would need no lookup. But iroh plans to replace its IDs, and a name would then change or need the same lookup. Until then, whoever broke the hub's elliptic-curve iroh key could get a certificate for its name.
- **Waiting for iroh's new IDs.** The date would depend on iroh, and names would change again if the IDs did.
- **Ending TLS at the gateway.** One wildcard certificate would cover every hub, and the gateway could show a page when a hub is asleep. It could also read every page and cookie.
- **A hub getting its certificate through the gateway,** by a web challenge. Someone who broke into the gateway could get one too.
- **A container on the relay's machine.** Both need port 443, and each gateway release would drop every connection through the relay.
- **Protocols other than HTTPS.** `psql` and `ssh` can't carry a browser's login, and SSH sends no hostname.

## What it costs

- **Roundhouse can still impersonate a hub.** It controls the domain's DNS, so it could get a certificate for a hub's name. The public Certificate Transparency logs would show it.
- **A name lasts only as long as its key.** A hub that loses its data directory gets another name. If ML-DSA weakened, the function would have to record a new key for each name while the old one could still be trusted.
- **Those logs list every hub that has a certificate,** and DNS shows its iroh key, so the hub has [one only for this](public-address-on-a-separate-endpoint.md). Scanners find new names within seconds, so whatever a hub serves there has to be safe for a stranger to reach.
- **Roundhouse runs another machine and the certificate function,** and has to keep the domain while anything trusts a name on it.
- **Let's Encrypt limits new certificates for each domain,** 50 a week by default, across all hubs.
