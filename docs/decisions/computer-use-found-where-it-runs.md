# Whether a machine can use apps is found as a chat's helper starts there, and the hub keeps only whether agents may

**Status:** Decided. Built: the hub's setting, its answer to each call, and the helper saying it has no driver or no Accessibility. The switch in Settings isn't built.
**First recorded:** 2026-12-12, in #3631.

An agent uses the apps of the machine its workspace's worker runs on. Whether that machine can is found there, as the chat's first use of an app starts its helper, which says it's ready or what's missing. The hub keeps only the person's choice, whether computer use is on, with one switch for every workspace. It gives the `computer` server to every agent launched while it's on, wherever its workspace runs, and answers each call's ask from that choice alone. This replaces where [computer-use-through-cua-driver.md](computer-use-through-cua-driver.md) said the driver runs, on the computer the hub is on.

Three things decide whether a machine can use apps. The first two are known only on the machine, and can change after its worker starts:

- **A desktop the helper runs in.** On a Mac, that's a user logged in to their desktop, with or without a screen, and on Windows the user's interactive session. On Linux it's an X server, which can be virtual. A process outside one, such as a hub installed as a service and its workers, can't open apps or make a display.
- **A way into apps.** On a Mac that's Accessibility, which a person grants along with Screen Recording. On Windows it's UI Automation, and on Linux AT-SPI.
- **A driver for the OS in our build,** which has one for a Mac and Windows.

## Chosen over

- **The hub's own machine deciding,** from what its build can do, with only workspaces on the local provider given the server. It held only while local's workers ran beside the hub, it made one provider special, and a hub installed as a service would offer a switch that can't work.
- **Each provider declaring whether its machines can use apps.** It's known before any worker starts, so the hub could hide the switch where nothing can. But a provider can't know whether a person is logged in or has granted the permissions, and an agent in a Linux sandbox could install an X server.
- **Each worker saying so as it connects.** It's wrong once someone logs in, grants a permission or sets up a display after.
- **A switch for each provider,** to let agents use apps on some machines and not others. One is simpler, and each app is still asked about before an agent uses it.

## What it costs

- **An agent whose machine can't use apps still lists the `computer` server,** and its first call is refused, saying what's missing.
- **A hub whose workspaces can't use apps still shows the switch,** such as one whose workspaces are all in Linux sandboxes.
