# Connecting to a hub

The desktop app and the iPhone app each stay connected to a hub, which is a hub on this Mac or a paired hub, as `hubs.md` says. When the connection drops, the app connects again by itself, and says what to do when only you can fix why it can't.

- **An app whose connection to its hub goes connects again by itself.** Both apps do this, with a hub on this Mac and with a paired hub. The app tries again at once, and then after longer and longer waits, never more than half a minute apart, until it connects. Meanwhile the desktop app says why the last try failed, in the hub switcher, as `sidebar.md` says, and in place of the workspace when none is open. The iPhone app says it's trying. A hub that stops answering counts as gone, so the app drops its connection and tries again.
- **When only a person can fix what stops the connection, the app says what to do and waits for them.** That happens when the hub no longer knows the device, as after someone revokes it, or when the hub is newer than the app across a protocol break. A protocol break is a change in how apps and hubs talk that older versions can't follow. With a paired hub, the desktop app also waits when the system's credential store won't give it the key it proves itself with. With a hub on this Mac, the desktop app waits when it can't start the hub, when the two are across a break, and after Stop Hub, as `menus.md` says. The desktop app says why, with a button such as Pair again or Try again. The iPhone app says why on its hub screen, and tries again when you come back to it, as `mobile.md` says.

  | Platform | The system's credential store |
  |---|---|
  | Mac | The Keychain. |
  | Linux | The Secret Service. Where there's none, the app keeps its key in a file, which reaches a hub on this Mac and no paired hub. |
  | Windows | The Credential Manager. |

- **While the app isn't connected to its hub, what you type waits, and a button that asks the hub for something says it couldn't.** The same holds for a moment after it connects, while it loads what the hub holds. Send, in the composer where you type a prompt, is off, and what you typed stays there. A rename, and an edit of a queued prompt, stay open with what you typed. Stop, deleting a comment and closing a terminal's tab say they couldn't, and you can press them again. *Not built:* the iPhone's Send (#2875), and on the diff, Comment, or Save while editing a comment, and the arrow that sends your answer to an agent's question (#2878). Each takes what you typed and hands it back, saying it couldn't be sent.
- **Across a protocol break with a paired hub, the app says whether the hub or the app needs updating.** When the hub is the older side, the app names the hub's machine, says which version of Roundhouse each side runs, and says to update Roundhouse there. It can't give the version of a hub too old to say it, and the iPhone app doesn't give the version it runs. The app keeps trying that hub, so it connects once someone updates it.

  **A paired hub older than the app.**

  ![Studio needs updating](../screens/hub-older.png)

- **When the app is the older side, the desktop app offers to update itself.** It says which version each side runs. Restart to update installs an update that's already downloaded. Otherwise Check for updates looks for one, and the app says when nothing newer was found. A build that doesn't update itself says to update Roundhouse on this Mac, with Try again. The iPhone app says to update Roundhouse on the iPhone, and gives the hub's version.

  **The app's update is downloaded.**

  ![Roundhouse on this Mac needs updating, with Restart to update](../screens/app-older-ready.png)
