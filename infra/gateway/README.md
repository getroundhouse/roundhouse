# Gateway

The machine that gives hubs public HTTPS names. It runs [`apps/gateway`](../../apps/gateway/), which reads the hostname a client asks for and carries the connection to that hub over iroh, without decrypting it.

[`../gateway.tf`](../gateway.tf) defines the machine, its firewall, which opens only TCP 443, and the DNS zone for the domain hubs' names are under. `gateway.` under that domain is the machine's address, and each hub's names point at it.

The machine runs Fedora CoreOS and has no login. It's set up at its first boot with Ignition, which `../gateway.tf` writes from these:

| File | What it holds |
|---|---|
| `gateway.container` | The gateway's Quadlet unit, with the domain and the relay left for `../gateway.tf` to fill in |
| `journald.conf` | How long the machine keeps its logs |
| `../relay/updates.toml` | When the OS reboots into its updates, as the relay does |
| `../relay/wired.nmconnection` | The machine's network, the same as the relay's |

**A change to any of them replaces the machine on the next apply.** Public names don't answer for the few minutes the new one takes to boot, pull the image and get its DNS records.

## Deploying the gateway

**A merge to `main` deploys it.** [`gateway-image.yml`](../../.github/workflows/gateway-image.yml) builds the image and pushes it to `ghcr.io/getroundhouse/gateway`. The machine looks for a new one every hour and restarts on it, which cuts the connections open at the time. None lasts over a minute.

The image carries a static Linux x86-64 executable and [musl's copyright notice](../../apps/gateway/musl.txt). Rust's target supplies musl, so a musl security fix needs a rebuild with a Rust toolchain that includes the fix. The build rejects executables that need a dynamic loader or shared library.

Pull requests run the gateway tests directly on the Linux runner. On `main`, a separate job builds the image, starts it and pushes it if the checks pass. Run the workflow by hand on a branch to test the image without publishing it.

Build the same image locally from the repository root with the following command.

```sh
docker build --platform linux/amd64 -f apps/gateway/Containerfile -t roundhouse-gateway .
```

To undo a bad deployment, revert it on `main`. To rebuild and publish without a change, run the workflow by hand on `main`.

No one has to apply it, as they do the relay's image. A bad build can stop public names answering, but it can't decrypt what the gateway carries or change DNS.

## The first apply

1. **Make the image public,** in the package's settings on GitHub. It's private when first published, and the machine pulls it signed out. The organization's Packages settings have to allow public packages first.
2. **Apply `infra/`,** as [`../README.md`](../README.md) says.
3. **Set the domain's nameservers** to the `public_nameservers` the apply prints, where the domain is registered. Turn DNSSEC off there too, since the zone isn't signed. Resolvers can take an hour or more to follow.
4. **Check it accepts connections:** `nc -vz gateway.DOMAIN 443`.

The alarm goes off until the nameservers have changed.

## Logs

Each connection leaves a line with the time, the client's IP address, the hub and the bytes carried. People are told that's all it keeps, and only for 7 days, so the machine's journal is deleted by age and goes nowhere else.

## When it's down

Route 53 connects to port 443 every 30 seconds from several places. A CloudWatch alarm emails the address alerts go to after two minutes of failures, and again when it's back. That shows the gateway accepts connections, not that it reaches hubs.
