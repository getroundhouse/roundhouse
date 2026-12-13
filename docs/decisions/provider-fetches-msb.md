# The microsandbox provider fetches `msb` and `libkrunfw`, rather than shipping them

**Status:** Decided, built. A hub on a Mac has made a sandbox with the pair it fetched.
**First recorded:** 2026-12-13, in #3817.

The microsandbox provider fetches the `msb` that runs its VMs, and the `libkrunfw` that `msb` loads, from microsandbox's own release of its library's version. It checks the archive against a SHA-256 this repository pins, and keeps the pair in a separate folder in microsandbox's home. The fetch starts as the provider does, and making or starting a sandbox waits for it. `--msb` names another `msb`, and then nothing is fetched. The owner chose it on 2026-12-13.

It replaces the part of [microsandbox-provider.md](microsandbox-provider.md) that has `msb` come from microsandbox's own install on the hub's machine. Homebrew updates that `msb` by itself, and the library refuses one newer than itself, so a hub's sandboxes could stop being made without the provider changing.

## Chosen over

- **The pair in the provider's archive,** beside its program. It works with no network, and everything published is signed by us. But `libkrunfw` holds a Linux kernel, under GPL-2.0, which [no-strong-copyleft.md](no-strong-copyleft.md) keeps out of what ships, and whoever publishes it has to offer its source. Our release would also have to sign microsandbox's `msb` for a Mac, which is signed ad hoc, for Apple to notarize the archive. Each archive would grow by about 35 MB.
- **The pair built into the provider's program,** with the library's `embed-binaries`. It's one flag, and takes the same exception. The Mac's `msb` would stay microsandbox's ad hoc one, where notarizing doesn't look. The library unpacks it only when microsandbox's home has none, so an older install would win.
- **`msb` from microsandbox's own install,** with the provider saying so when it isn't the library's version. A person would still install it and keep it at that version by hand.

## What it costs

- **A provider's first start, and its first after the library's version changes, needs GitHub,** for about 35 MB. A sandbox made meanwhile waits for it.
- **A Mac runs an `msb` our release didn't sign,** as it did with Homebrew's.
- **The release and each archive's checksum are pinned beside the library's version,** and Renovate moves them with it in one PR. A test fails unless they're one version.
