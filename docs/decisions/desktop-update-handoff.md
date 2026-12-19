# The outgoing desktop app retires its local hub before an update

**Status** Decided on 2026-12-18. This replaces the cross-version management guarantee in [Clients dial the hub](clients-dial-the-hub.md).

The app already knows how to speak to its running hub. After saving pending work it asks the local on-demand hub to restart, prevents automatic replacement and waits for the hub to release its lock. The hub drains requests and setup scripts while workers keep running. Only then does the app ask [Velopack](velopack.md) to install the verified update after the app exits.

**Restart to update** opens the updated app. **Quit** relaunches it with `--start-hub-only` to start the matching detached hub and exit without a window. **Stop Hub and Quit** explicitly stops the workers and installs without relaunching. The app leaves other machines, services and manually started hubs alone.

## Chosen over

- **A permanent management protocol.** Keeping a separate service or allowing requests before Hello would make every future version responsible for those messages and their framing.
- **Waiting for the user to reopen the app.** Workers need a replacement hub before they give up reconnecting.

## What it costs

An update can delay quitting. If installation or relaunch fails after exit, workers have their usual time to reconnect. Manual installations and already incompatible builds can require a compatible client on the hub's machine.
