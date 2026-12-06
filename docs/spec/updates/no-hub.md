# When there's no hub

What the window shows when this computer's hub isn't running, and how to start it again. Someone can have stopped it, or the app can have failed to reach it or start it.

- **A hub installed as a service that someone has stopped stays stopped, and the app starts no hub in its place.** It stays stopped once it's stopped with `roundhouse hub stop`, or by the machine's service manager, until someone starts it. A hub the app started in its place would open the service's workspaces and chats, and the service's hub couldn't start again until that one stopped. The hub the app started stays stopped too, once someone has stopped it with Stop Hub, as `menus.md` says.
- **A stopped hub leaves the workspace on screen, and the strip along the window's top says the hub is stopped.** Where no workspace is showing, the main pane says so instead. The hub switcher, above Home in the sidebar, says `Stopped`. For a hub installed as a service, the strip and the main pane also say that it's installed as a service, so the app won't start a hub in its place. Where the app can start the hub, the strip has a button, `Start`, the main pane has `Start the hub`, the hub switcher's menu has `Start the hub`, and the item in the menu bar has `Start Hub`.

  | Platform | Where a stopped hub can be started |
  |---|---|
  | Mac | Each of those, for the app's hub and a service's alike |
  | Linux | The strip, the main pane and the hub switcher, for the app's hub. A service's hub can't be started from the app: the strip and the main pane say the command that starts it, and the main pane has `Try again`. Linux has no item |
  | Windows | Each of those, for the app's hub, with the item in the system tray. A hub isn't installed as a service on Windows yet (#2117) |

  **A hub installed as a service, stopped, with no workspace showing.**

  ![This Mac's hub is stopped, installed as a service](../screens/service-stopped.png)

- **Start starts the hub, and the app connects once the hub is listening.** The app also connects by itself once the service's hub is started another way, such as from a terminal or by the machine starting again. So a service's hub that stops for a moment as it restarts, such as for an update, leaves the workspace on screen. If Start can't start the hub, an error bar along the window's top says why, and what to do. If the window was closed, with the app still running in the menu bar, it opens again to show that.

  | Platform | Starting a service's hub |
  |---|---|
  | Mac | Start has launchd start it, which asks for no password. Where launchd no longer has the service, the error bar says the command an administrator types to register it with launchd again |
  | Linux | *Not built:* Start (#2967). The strip and the main pane say the command that starts it |
  | Windows | A hub isn't installed as a service on Windows yet (#2117) |

- **A `roundhouse` command typed while the service's hub is stopped says so,** with the command that starts it, rather than starting a hub in its place.
- **When the app can't reach this computer's hub, or start one, the main pane says why, and has a button, `Try again`.** It shows in the main pane whether or not a workspace was showing. `Try again` tries once more, and the app connects if the hub is there by then.

  **The app couldn't reach a hub, or start one.**

  ![No hub](../screens/no-hub.png)
