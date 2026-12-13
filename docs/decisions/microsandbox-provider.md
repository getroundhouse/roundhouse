# The microsandbox provider embeds microsandbox's library, and its workers dial the hub

**Status:** Decided, built in part: a workspace runs in a sandbox made from a stock image, without base images.
**First recorded:** 2026-11-20, in #2115.

The microsandbox provider runs each workspace in its own microVM on the hub's machine. Its program, `roundhouse-microsandbox`, is a separate one that the hub runs, as every provider's is (`providers-over-stdio.md`, `providers-reach-their-own-machines.md`), and calls microsandbox's Rust library, rather than running the `msb` command line and reading what it prints. The owner chose it on #2115.

The library runs each VM in a separate process, `msb machine`, so only `msb` is signed with the hypervisor entitlement. The provider fetches `msb`, and the `libkrunfw` it loads, from microsandbox's own release of the library's version, as it starts, and checks them against a checksum this repository pins. The owner chose that on 2026-12-13, on #3817. `--msb` names another. *Unconfirmed:* no hub has run a provider that fetches them.

The provider only makes, starts, stops and destroys sandboxes. Each sandbox's worker dials the hub itself, with the ticket the hub gives at `start`, as `workers-dial-the-hub.md` says, so the provider is never in a worker's stream:
- **A UDP port on the hub's machine is forwarded into each sandbox,** to the port the worker binds there. The worker advertises `127.0.0.1:<port>`, so the hub opens a direct path to it, since UDP from a VM out to its host never forms one, as #2451 found.
- **The worker starts itself in a new session,** with `roundhoused worker --ticket … --detach`, and keeps its own log, since a process run in a sandbox ends with the command that ran it.
- **The worker ends itself and what it left,** with `roundhoused end-worker`, which finds them as the local provider does, so the provider holds no script for it.
- **Before it starts the worker, the provider checks it's the hub's build,** by its `--version`, and fails the start saying so if it isn't, since `providers.json` names the builds by hand until #2032 and #600 tie them to the hub's. *Unconfirmed.*

How a sandbox gets what a workspace needs, until #2198 settles it for every provider:
- **A stock image,** `ubuntu:24.04`, set up once it has booted by a script the provider carries, within ten minutes. It installs `git` and `curl`, makes the user the worker runs as, who can `sudo` without a password, and installs the agents' command lines. Neither the image nor the script can be changed with a flag, since the script, the user and the paths the provider runs the worker at all assume them. *Unconfirmed.*
- **The worker** is the one the hub gives at `start`, as the provider protocol has it, written into the sandbox and kept while its checksum matches.
- **No credentials** go into a sandbox, since the hub hands them to the worker at each launch.

## Chosen over

- **Driving the `msb` command line,** which was known to work from a launch daemon (`docs/reference/launchd.md`). The library gives typed calls and errors.
- **`msb` and `libkrunfw` in the provider's archive, or built into its program** with the library's `embed-binaries`. Either works with no network. But `libkrunfw` holds a Linux kernel, under GPL-2.0, which [no-strong-copyleft.md](no-strong-copyleft.md) keeps out of what ships, and whoever publishes it has to offer its source. In the archive, our release would also have to sign microsandbox's `msb`, which is signed ad hoc, for Apple to notarize it.
- **`msb` from microsandbox's own install on the hub's machine,** which is how it was first built. Homebrew updates `msb` by itself, and the library refuses one newer than itself.
- **Relaying the worker's stream through the library's `exec`,** as the provider did before workers dialed, which put it in every byte the worker sent.

## What it costs

- **About a hundred crates** the rest of the workspace doesn't use. The provider is left out of the default members, so `cargo test` doesn't build them.
- **A provider's first start, and its first after the library's version changes, needs GitHub,** for about 35 MB. A sandbox made meanwhile waits for it.
- **A Mac runs an `msb` our release didn't sign,** as it did with Homebrew's.
- **The checksums are pinned by hand,** so a change to the library's version changes them too. A test fails until the version beside them is the library's.
- **A sandbox needs the internet to connect to its hub,** since a worker's connection starts through its hub's relay. Its data then goes over the forwarded port.
