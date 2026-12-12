# A provider is published apart from the hub, and a hub runs the newest one it can speak to

**Status:** Decided, built in part: a Linux release publishes and lists the microsandbox provider with `tools/publish`, and `crates/update-feed` reads the list. A Mac's publishes none, and no hub reads it.
**First recorded:** 2026-12-12, in #3754.

Each release publishes its build's providers as separate archives, beside the hub's, for each platform a provider runs on. A platform's providers are listed in `providers.<channel>.json`, beside its feed and signed with the feed's key. The list names each provider, the release it was built from, the one version of the provider protocol it speaks, and its archive, with its size and checksums. It keeps the newest of each provider for each version of the provider protocol.

A hub runs the newest provider listed that speaks a version the hub speaks, whichever release it was built from. A hub speaks the current version and the one before, as `docs/principles/versions.md` says, so the two work together until the protocol has broken twice between them. A provider says what it can do in its hello, so a hub goes without what an older provider can't do, and never asks for what its own build doesn't know.

This is the start of a list a person picks a provider from, in the app or in the hub's configuration, and Roundhouse publishes the first. The owner chose it on 2026-12-12. A hub had been updated to a build that keeps base images, and it ran a provider someone built by hand before that, which keeps none, with no sign why.

## Chosen over

- **The provider in the hub's archive,** updated with the hub. There would be no list and no download. But the Mac's bundle and both packaging scripts would change, and change back once providers come from a list.
- **The provider as a command of the daemon.** Its hundred or so crates would be in every build of the daemon, and so in the worker every machine fetches.
- **The provider listed in the feed, on its release's full package,** as the hub's archive is. Nothing more would be signed. But the feed keeps only the newest few releases, so it couldn't keep the last provider that speaks an older version, and a provider from outside this repository has no release to be listed on.
- **One list for every platform.** Each platform's release job would read, change and write the same file, and they run at once.
- **A hub running only its release's provider.** No two builds would ever have to work together. But a fix to a provider would reach a hub only as the hub updates, and a list would have to keep every release's.

## What it costs

- **A break in the provider protocol needs a new version.** Until a provider was published, such a change was made to version 1 in place.
- **A provider relies on the worker's command line,** where it runs the worker by name, as microsandbox's does. That worker is the hub's build, which can now be another than the provider's.
- **Each release signs one more file for each platform.**
- **A release whose run stops after its feed is up publishes no providers.** The next release's take their place.
- **A provider's archive goes once a newer one takes its place in the list.** A hub that has it keeps running it.
- **A hub's provider can change without the hub updating.** *Unconfirmed:* when a hub looks for a newer one.
