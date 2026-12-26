# On a Mac, launchd starts the hub through a launcher that stays the same in every release

**Status:** Decided, and built. Adds to [the hub's bundle](hub-bundle-on-a-mac.md), [the hub's copy](hub-runs-from-its-own-copy.md) and [the hub as a service](hub-package.md).
**First recorded:** 2026-12-26.

macOS ties [local network access](../reference/macos-permissions.md#local-network) to the exact build of the app that started a hub. After the desktop app updates, workers that were already running can't reach the network, and neither can their agents. A hub installed as a service needs a new answer for every build.

So a Mac's release ships a launcher, a small app that starts the hub build it's given and waits for it. launchd starts the launcher. macOS then asks about the launcher and applies its answer to the hub, the workers and what agents run.

- **The desktop app contains the launcher** and registers it with `SMAppService`. When it needs a hub, it asks launchd to run the launcher. The hub still runs from a copy for its build.
- **For a service, `roundhouse hub install` puts the launcher at a fixed path** beside the versioned builds. A hub's update leaves it alone.
- **The launcher does nothing else.** It passes a request to stop to the hub and exits as the hub exits, so launchd knows whether to start a service's hub again.
- **It's built once, and each release ships that same file.** A new compiler or version number changes the build, and macOS then blocks the workers already running.
- **People see it as Roundhouse Hub.** It has a separate identifier, `dev.getroundhouse.hub-launcher`, which can't change.

This also takes the hub and its workers out of the desktop app's process group, which macOS calls a [coalition](../reference/launchd.md#dock-tiles-and-login-items). Force-quitting Roundhouse from the Dock leaves them running. The launcher stays running so a window that an agent opens and closes doesn't leave a Dock tile that holds them.

## Chosen over

- **Restarting every worker when the app updates.** Each update would stop the agents at work.
- **Giving every desktop build the same UUID.** Apple asks for a unique one in each build, and crash reports are matched by it.
- **launchd starting the hub directly.** Each hub build has a different UUID, so macOS would ask again after every update, even at a fixed path.
- **A launcher that starts the hub and exits.** Permissions hold, but force-quitting the tile left by an agent's window could stop the hub and every agent.
- **Running a service's hub as root.** macOS exempts root, but not the ordinary user's processes that root starts. Agents would have to run as root too.
- **Leaving it, and explaining it in the guide.** Agents would lose the network at every update, with an error that doesn't mention permission.

## What it costs

- **People approve some permissions once more.** On a Mac with the app, that's the local network and Accessibility, which has to be added by hand. Full Disk Access and Screen Recording carry over from the app. A service asks again for everything.
- **The update that brings the launcher still blocks running workers,** since the old app started them.
- **Someone can turn the launcher off** in Login Items & Extensions. That stops the hub and its agents. The app then starts a hub itself, as it did before, and the permissions follow the app's build again.
- **The launcher can't come from the ordinary build.** A release has to check that it ships the same file as the last one.
