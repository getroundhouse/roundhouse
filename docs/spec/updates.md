# Updates

What someone sees when the app or its hub updates, how a hub is installed, or when there's no hub.

- **Updating never stops running agents unless you choose to.** The app downloads a new version by itself, and installs it as you quit. The next time it opens, it restarts its hub on the new version, and each agent carries on where it was. Each workspace moves to the new version once nothing in it is at work. The files below say what each step shows.
- **The app downloads each update in the background, and installs it when you quit.** Until you quit, the app and its agents carry on as they were. Installing as you quit doesn't open the app again. What quits the app differs by platform, as `menus.md` says. `Restart to update` installs an update sooner, as `updates/update-card.md` says.

  | Platform | What the update replaces |
  |---|---|
  | Mac | The app, where it is, such as in Applications |
  | Linux | The AppImage, where it is |
  | Windows | The app, in this user's folder |

- **An app that's far behind still updates, in steps.** It can take more than one update to catch up, each installed as any other is. No step stops an agent at work, since the app takes only a release that can carry on with the agents running.
- **An older hub keeps working with a newer app.** The app hides or turns off what that hub can't do, such as reloading a chat's MCP servers, and says the hub needs updating when you try it. Only a protocol break, where the two are too far apart in version to talk, stops the app working with its hub. Then the main pane says so, and offers to restart a hub the app started, saying how many agents that stops.
- **The app manages one hub, this Mac's, and leaves every other to whoever runs it.** The app's hub is the one it starts on this Mac when it needs one, while no hub is installed as a service there. The app restarts that hub, updates it along with itself, and can stop it. It leaves alone a hub installed as a service, one someone runs themselves, and any hub on another machine. It connects to such a hub and says when it's older, but never starts, restarts or stops it. The one exception is Start, for a service someone stopped, as `updates/no-hub.md` says.
- **Nothing about updating opens a dialog of the system's, or a notification,** since every change merged is published as an update, and a dialog for each would interrupt. Checking for updates answers on the build line. Before restarting to update would lose what's typed, the update card asks, in place of its `Restart to update` button. The one dialog is the app's, over the window, which asks before the card's `Restart now` stops agents.

| File | Covers |
|---|---|
| `updates/build-line.md` | The line at the bottom of the sidebar: which version is running, checking for updates, and problems updating |
| `updates/update-card.md` | The card over the build line: restarting to update, and an update finishing |
| `updates/new-version.md` | The hub, each workspace and each chat moving to a new version |
| `updates/installing-a-hub.md` | Installing and uninstalling a hub as a service |
| `updates/typing-roundhouse.md` | Typing `roundhouse` on a service's machine |
| `updates/updating-a-hub.md` | Updating a hub installed as a service |
| `updates/no-hub.md` | A stopped hub, or one the app couldn't reach or start |

