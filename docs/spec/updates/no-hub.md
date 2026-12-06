# When there's no hub

What the window shows when this computer's hub isn't running, and how to start it again. It can be stopped on purpose, or the app can fail to reach or start it.

- **A hub installed as a service that someone has stopped stays stopped, and the app starts no hub in its place.** A hub the app started would otherwise take the service's workspaces and chats until the machine started again. The app's own hub stays stopped too, once someone has stopped it with Stop Hub, as `menus.md` says.
- **A stopped hub leaves the workspace on screen, under a strip along the window's top that says the hub is stopped.** The strip has Start, which starts it. Where no workspace is showing, the main pane says the hub is stopped, with Start the hub. The hub switcher, above Home in the sidebar, says Stopped, with Start the hub in its menu. The item in the menu bar, where the app has one, has Start Hub. For a service, the strip and the main pane also say that the hub is installed as a service, so the app starts none in its place.

  **A hub installed as a service, stopped, with no workspace showing.**

  ![This Mac's hub is stopped, installed as a service](../screens/service-stopped.png)

- **Start starts the hub, and the app connects once the hub is listening.** For a service on a Mac, Start has launchd start it, which asks for no password. The app also connects by itself once the service is started some other way, such as from a terminal or by the machine starting again. So a service's hub that stops for a moment as it restarts, such as for an update, leaves the workspace on screen. If Start can't start the hub, a bar along the window's top says why, and what to do, such as the command an administrator types to load the service again. If the window was away in the menu bar, it comes back to show that. *Not built:* Start on Linux, where the strip and the main pane say the command that starts the service instead, and the main pane has Try again (#2967).
- **The command line says the hub is stopped too,** with the command that starts the service, rather than starting a hub in its place.
- **When the app can't reach this computer's hub, or start one, the main pane says so, with why and Try again.** It says so whether or not a workspace was showing. Try again tries once more, and the app connects if the hub is there by then.

  **The app couldn't reach a hub, or start one.**

  ![No hub](../screens/no-hub.png)
