# A hub uses relays Roundhouse runs, unless its machine names others

**Status:** Decided, and built.
**First recorded:** 2026-11-30, in #3063.

Roundhouse runs its own relays, one machine for each region, and every build's hub uses them unless `ROUNDHOUSE_RELAYS` on its machine names others. A test's hub uses none. A hub reaches a relay only once something needs it: as it starts if a device has paired, and otherwise once it makes a pairing link or gives a worker on another provider's machine a ticket. Each relay is upstream's `iroh-relay`, unchanged, at the version of iroh the workspace uses, on Fedora CoreOS, which updates itself. `infra/` defines the machines, their addresses, their firewall and their DNS with the rest of our Terraform, and `infra/relay/README.md` says how they're run. A relay is open to anyone, with what each client sends rate-limited, since the traffic through it is encrypted end to end, so what an open relay risks is its bandwidth.

n0's public relays, which hubs used before, are too slow to carry a workspace: one carried 0.12 MiB/s between two endpoints that had no direct path, where ours carried 10 MiB/s, the limit each client is given.

## Chosen over

- **n0's public relays,** which are too slow.
- **n0's managed relays,** run by n0 for one customer, at $199 a month for each region on top of a plan.
- **Our own relay binary, on the `iroh_relay` library.** Upstream's config, its certificates and its access modes are in its binary rather than the library, so ours would copy most of it, and an open relay needs nothing upstream lacks. One waits until something does, such as admitting only Roundhouse's hubs.
- **Ubuntu with automatic security updates, or Flatcar.** Ubuntu can't roll back an update that fails to boot. Flatcar does what CoreOS does.
- **A relay in the hub's archive,** for someone who runs their own hub. They run upstream's `iroh-relay` and name it.
- **n0's relays for development builds,** with ours only in releases. Development builds are where remote workers are tried, so they use what releases use.
- **A shared token built into the app, to keep out what isn't Roundhouse.** An app that's open source can't keep it secret, and changing it cuts off every hub still on the old one.

## What it costs

- **Roundhouse runs and pays for a machine in each region,** and the bandwidth past what each includes.
- **A relay's restart, for an update of iroh or of its machine, drops every connection through it** until iroh connects them again. The OS reboots into its updates in a set hour each day.
- **Anyone with iroh can use the relays,** within each client's limit, until using them takes an account.
- **A hub can be reached through one relay at a time,** so until clients can look a hub's relay up by its key, there's one region, and a client paired with a hub keeps reaching it only while the hub's relay stays the same.
- **A hub names other relays only through `ROUNDHOUSE_RELAYS`,** not in Settings. It's a comma-separated list of `https` or `http` URLs, and a hub given one it can't read doesn't start.
