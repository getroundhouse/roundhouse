# A provider is published apart from the hub, and a hub runs the newest one it can speak to

**Status:** Decided and built. Updated on 2026-12-24 for independent provider channels.
**First recorded:** 2026-12-12, in #3754.

Each provider ships independently for each platform it supports. Roundhouse builds Microsandbox in the same repository as the hub. It uses the version of the commit that built it. A change to the desktop alone can ship without a new provider build.

Each provider has a signed record per platform. It names the provider and target and lists the newest release for each provider protocol on Stable and optionally Edge. Each release includes its archive name, size and SHA-256. Promotion selects existing archives.

A provider [follows the hub’s channel](../guide/reference/updates.md#machine-providers). Only a signed record that omits Edge directs an Edge hub to Stable. The hub keeps a newer compatible installation across channel changes.

The original problem was a hub that supported base images running an older provider built by hand. It offered no explanation for the missing feature. Publishing providers gives the hub a way to discover compatible updates.

## Chosen over

- **Publishing the provider with every app build.** This simplifies scheduling but repeats builds and Mac notarization for changes outside the provider. Separate records also let a provider ship on fewer platforms or offer Stable alone.
- **A channel picker for each provider.** Inheriting the hub’s channel keeps one choice for everyone using a hub.
- **Bundling the provider with the hub.** This saves a download at first use but ships every provider to everyone.
- **Building providers into the executable.** Every installation would carry all the dependencies of each provider.
- **The provider listed in the feed, on its release's full package,** as the hub's archive is. Nothing more would be signed. But the feed keeps only the newest few releases, so it couldn't keep the last provider that speaks an older version, and a provider from outside this repository has no release to be listed on.
- **One list for every platform.** A platform whose providers didn't build or sign would hold the others' back.
- **A hub running only its release's provider.** No two builds would ever have to work together. But a fix to a provider would reach a hub only as the hub updates, and a list would have to keep every release's.

## What it costs

- **A break in the provider protocol needs a new version.** Until a provider was published, such a change was made to version 1 in place.
- **A provider relies on the worker's command line,** where it runs the worker by name, as microsandbox's does. That worker is the hub's build, which can now be another than the provider's.
- **Older hubs need the signed Edge list for their platform.** Roundhouse keeps publishing it beside the individual records. The first Stable promotion creates the individual record.
- **Provider qualification runs separately for each target.** A provider can reach Stable before or after the app built from the same commit.
- **An archive stays while a channel or the frozen list references it.** A hub can keep a newer compatible version locally after the publisher removes the archive.
- **A hub’s provider can change without the hub updating.** The hub checks each time it starts one.
