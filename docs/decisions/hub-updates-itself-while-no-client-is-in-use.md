# A hub installed as a service updates itself while nobody is using a client of it

**Status:** Decided, and built.
**First recorded:** 2026-12-14, in #3949.

A hub [installed as a service](hub-package.md) updates itself, unless someone turns that off, in the app's Settings, or by installing the hub with `--auto-update=false`. That holds for every such hub, including those installed before this. The hub updates to the release it would offer a client, as soon as no client of it is in use. It downloads, checks and restarts on the release as it does when a client asks, and a client can still ask at once.

A client is in use while someone could be working in it:

- **The app is in use while its window shows, and its computer has had input in the last 30 minutes or so.** An app hidden in the menu bar or the system tray isn't, though it stays connected. On Linux, which can't tell, it's in use while its window shows.
- **The iPhone app is in use while it's on screen.**
- **A `roundhouse` command is in use until it ends,** and so is an app from before this, while it's connected.

The hub doesn't check which protocol versions its clients speak. A client that comes back two protocol breaks behind it can't connect, and the app says `Update required`, and that it's the app that needs updating. The app updates itself, so it catches up as it restarts.

Agents at work don't hold an update back, since they outlive it wherever workers outlive their hub.

## Chosen over

- **Updating only when a client says,** as [the archive's record](hub-package.md) chose. A hub on a server nobody looks at falls behind, and two breaks behind, its clients can't reach it.
- **Off until someone turns it on.** A hub that's set up and left, which most needs updating, would fall behind unless someone thought to.
- **Holding back for every client connected.** The app stays connected to each hub it has shown since it opened, even hidden in the menu bar, so one computer left on would hold the hub back for good.
- **Updating anyway once it has waited a day.** It could restart under someone working, every day.
- **Holding an update back until every device speaks the new release's protocol.** The hub would keep the version each device last spoke, and the feed would list each release's client versions. A device kept away would hold the hub back, or need an age past which it no longer counts.

## What it costs

- **A hub moves to a new release with nobody choosing it,** including a hub installed before this, whose person was told it updates only when they say.
- **The app tells the hub whether it's in use,** which adds a form to the client protocol, and needs how long the computer has had no input, read on each platform.
- **Someone who leaves the window showing for half an hour can come back to a hub that has restarted.** Their app connects again by itself.
- **A restart closes every browser session,** so an agent that had signed in to a site signs in again. It also stops the agents of a provider whose workers don't outlive their hub.
- **A client that can't update itself stays cut off,** such as the iPhone app, which is built from source, until it's built again.
- **A broken release lands with nobody watching.** The next release mends it only if the broken one still finds and takes updates.
