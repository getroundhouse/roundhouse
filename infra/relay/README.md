# Relay

The relay Roundhouse runs, which a hub names in its tickets so a worker on another network can reach it. It's upstream's `iroh-relay` image, unchanged, from the iroh release the workspace's iroh crate comes from. Each region has a machine of its own, with a hostname of its own, such as `usw1.relay.getroundhouse.dev`, since a relay connects only the endpoints connected to that one process. A hub is given every region's hostname, and iroh makes the closest its home relay.

`../relay.tf` defines each region's machine, its reserved IPv4 address, the firewall, and its hostname's records in the domain's zone in `../dns.tf`. It's applied with the rest of `infra/`, as `../README.md` says.

Each machine runs Fedora CoreOS, which updates itself, and is set up at its first boot with Ignition, which `../relay.tf` writes from this directory's files:

| File | What it holds |
|---|---|
| `iroh-relay.container` | The relay's Quadlet unit, which runs the image, pinned by tag and digest, as a systemd service |
| `iroh-relay.toml` | The relay's settings, with the hostname and the Let's Encrypt contact left for `../relay.tf` to fill in |
| `updates.toml` | When the OS reboots into the updates it has downloaded |
| `update-on-first-boot.service` | Updates the OS at the machine's first boot, and reboots into the update if there is one |
| `wired.nmconnection` | The machine's network, with the IPv6 address the host assigns it |

A machine reads them only at its first boot, so a change to any of them replaces the machine on the next apply. The reserved IPv4 address stays, so the A record doesn't change, while the AAAA record moves to the new machine's IPv6 address, and the new machine gets a certificate of its own. Let's Encrypt issues the same hostname five certificates a week, so a machine can be replaced at most five times a week.

## Updates

At its first boot, a machine updates to the newest Fedora CoreOS release at once, since the image it starts from can be weeks old. After that, the OS downloads each new release and reboots into it between 11:00 and 12:00 UTC, which drops every connection through the relay for about a minute until iroh connects them again. A release that fails to boot rolls back to the one before. The certificate and the Let's Encrypt account are kept in `/var/lib/iroh-relay`, which survives the reboot.

The relay's own version is the image's tag. Renovate updates its tag and digest in `iroh-relay.container` when n0 publishes a release. Merging that changes only the file, and the next apply replaces each machine. So apply it once the workspace's iroh crate is on the same release, not with every Roundhouse release.

## Ports

| Port | What it's for |
|---|---|
| TCP 443 | The relay itself, over HTTPS, and the Let's Encrypt challenge that issues its certificate |
| TCP 80 | iroh's check for a captive portal |
| UDP 7842 | Telling each endpoint the address it's seen from, so two endpoints can form a direct path |

Nothing else is open, and the machine has no login: what it runs is what Ignition gave it. The metrics, on port 9090, are served only on the machine.

## When it's down

Route 53 asks each relay for `https://HOSTNAME/ping` every 30 seconds from several places, at its IPv4 address, and a CloudWatch alarm emails the address alerts go to when that has failed for two minutes, and again when it's back. The email reaches that address only once it has confirmed the subscription from the first email AWS sent it.

## A new region

Add it to `relays` in `../relay.tf` and apply. `curl https://HOSTNAME/ping` answers once the machine has booted, pulled the image, and Let's Encrypt has issued its certificate, a few minutes after. Until Let's Encrypt can reach the machine at its hostname, the relay asks again every few seconds, and Let's Encrypt allows five failures an hour before it makes the relay wait.

## Limits

The relay is open to anyone, with `[limits]` in `iroh-relay.toml` bounding what each client sends and how fast new connections arrive. Without that section it has none. The traffic through it is encrypted end to end, so an open relay risks only its bandwidth.
