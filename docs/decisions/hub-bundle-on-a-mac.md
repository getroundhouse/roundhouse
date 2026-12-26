# On a Mac, a release ships the daemon in one bundle, which the app's hub and a service's hub run from

**Status:** Decided. Updated for [a separate worker](separate-worker.md). One answer doesn't cover every build for the local network, so [a launcher](launcher-on-a-mac.md) adds to this.
**First recorded:** 2026-12-01, in #3161.

A Mac's release wraps the daemon in an app-like bundle, `Roundhouse Hub.app`, with the identifier `dev.getroundhouse.hub`, and ships it in the plain `roundhoused`'s place: inside the app, and in the hub's archive. The app's hub runs from a copy of it. A service's hub runs from its build's bundle, and launchd's job names the bundle's program, with no `roundhoused` beside it. Linux and Windows ship the plain daemon.

macOS records what it has allowed a plain program against its path, and each build of a service's hub has a different path. It recorded a stand-in bundle against the bundle's identifier, named the bundle in its prompt, and didn't ask about the next build, in another folder, signed with the same Developer ID. So the bundle is there for one answer, such as that the hub may open files on an external drive, to cover every build.

This adds to [the hub's archive](hub-package.md), where a Mac's holds the bundle in `roundhoused`'s place, and to [the hub's copy](hub-runs-from-its-own-copy.md), which on a Mac copies the bundle. The bundle's program is named `Roundhouse Hub`, as the copy was, since 1Password's prompt names the program's file. The bundle never registers with macOS as an app, which that record chose against.

## Chosen over

- **One fixed path for a service's hub,** since macOS's answer for a path held for another build put there. Each update would put its build in a second place, and workers would need a rule for which they run from.
- **A bundle only for a service's hub.** A bundle's program doesn't verify once it's lifted out of its bundle, so the app would carry the daemon twice.
- **Putting the bundle together where it's used,** from the plain daemon. macOS refused a bundle put round the released daemon, and one signed with a Developer ID and not notarized. So only a release can make it.
- **Starting each provider's program as a program macOS asks about by itself,** which takes a call Apple doesn't document.
- **Leaving it,** and saying in the guide to answer the prompt after each update.

## What it costs

- **The daemon is a folder on a Mac and a file everywhere else,** in what copies, finds and removes the app's hubs, in the archive, in `roundhouse hub install` and in the hub's updater.
- **The identifier can't change.** A hub with another would be a new program to macOS, with nothing allowed.
- **Only a release shows whether a Mac runs its bundle.** Of those made on a developer's Mac, macOS ran only one sealed with no identity, so a checkout ships the plain daemon and tests seal their bundles. Each release starts a hub from its bundle before it publishes. *Unconfirmed:* that check.
