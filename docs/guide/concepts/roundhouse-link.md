# Roundhouse Link

Roundhouse Link is what Roundhouse runs on its servers for your hub: relays, and a gateway for its public address. Both carry encrypted traffic that Roundhouse can't read.

![Roundhouse Link in a hub's settings, with the public address on](../../spec/screens/settings-link-on.png)

## Relays

Paired devices and workspaces on other machines reach your hub through a relay when they can't connect directly, so you don't open any ports.

To use other relays, set `ROUNDHOUSE_RELAYS` on the hub's machine to their URLs, separated by commas. The hub can't have a public address then, and one that's on goes off until you remove the setting.

## Public address

A public address lets services on the internet reach your hub over HTTPS. It's off until you turn it on, and it works while the hub is running.

- **TLS ends at your hub,** which keeps the certificate's private key. The gateway passes the connection on without decrypting it.
- **Open it to see it work.** Your hub shows a page that says hello, with the hub's name from the address. Features that use the address have names under it, such as `oidc.` for [AWS](../guides/give-agents-access-to-aws.md), and everything else gets a `404`.
- **Anyone can find it.** Public Certificate Transparency logs list every certificate, so expect requests from strangers.
- **It doesn't expose the connection your devices use.** The address leads to a separate endpoint with a separate key.
- **Turning it off** closes it at once and removes its DNS records. If the hub can't remove them right away, it keeps trying. Turning it on again gives the same address.
- **The address comes from a key in the hub's data.** A hub that loses its data gets another address.

The hub requests its address when you turn it on, when the hub starts and once a day, to check that it works. If something fails, the page says what, and the hub tries again after a minute, then less often, up to once an hour. **Check now** and **Try now** do it at once. New addresses are limited to 5 a day for each network.

## What Roundhouse keeps

| | What | For |
|---|---|---|
| **Relays** | Error logs, which can include IP addresses and connection identifiers | 7 days |
| **Gateway** | Each connection's time, IP address, hub and amount of data | 7 days |
| **Certificate service** | Each request's time, IP address and hub | 7 days |
| | The hub's address, when it last asked, its last certificate and order, and whether it's blocked | No end date |
| | How many new hubs each network has added that day | 2 days |
| **DNS** | The address and its public key | Until you turn it off |

Roundhouse controls the address's domain, so it could get a certificate for your hub's address and impersonate it. Certificate Transparency logs would show that certificate.
