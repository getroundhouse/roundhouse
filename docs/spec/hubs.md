# Paired devices and connecting

Pairing a device, such as an iPhone or another computer, lets you use your hub from it. Every app stays connected to its hub by itself.

- **You pair a device with your hub by opening a link that works once.** On the hub's machine, `roundhouse device pair` prints the link, with a QR code that holds it. You scan the code with the iPhone, or paste the link into the desktop app on the other computer, as `sidebar.md` says. The link works for the first device that uses it, for ten minutes at most.
- **On the hub's machine, you can list the paired devices and revoke any of them.** `roundhouse device list` lists each device that has paired. `roundhouse device revoke`, given a device's name or the start of its ID, closes that device's connections at once. The hub then refuses the device until it pairs again.
- **A paired device can do everything you can do in the app on the hub's machine.** It can work in every workspace, change the hub's settings and accounts, and pair and revoke devices. It can stop, restart and update the hub. It can open a workspace's terminals, which run a shell on the hub's machine. So pairing a device trusts it with that machine.
- **A paired device reaches its hub wherever both have the internet.** It needs no VPN, and neither machine needs an open port.
- **An app whose connection to its hub goes connects again by itself.** Both apps do this, with this Mac's hub and with a paired one. The app tries again at once, and then after longer and longer waits, up to half a minute. Meanwhile the desktop app says why the last try failed, and the iPhone app says it's trying. A hub that stops answering counts as gone, so the app drops its connection and tries again.
- **When only a person can fix what stops the connection, the app says what to do and waits for them.** That's when the hub doesn't list the device, as after it's revoked, or when the hub is newer than the app across a protocol break. A protocol break is a change in how apps and hubs talk, which older releases can't follow. The desktop app also waits when it can't read its key from the system's credential store. With this Mac's hub, it waits when it can't start the hub, when the two are across a break, and after Stop Hub, as `menus.md` says. The desktop app says why, with a button such as Pair again or Try again. The iPhone app tries again when you come back to it, as `mobile.md` says.
- **While the app isn't connected to its hub, what you type waits, and what you click says it couldn't be done.** The same holds for a moment after it connects, while it loads what the hub holds. The composer's Send is off, and what you typed stays in the composer. A rename, and an edit of a queued prompt, stay open with what you typed. Stop, deleting a comment and closing a terminal's tab say they couldn't, and you can press them again. *Not built:* the iPhone's Send (#2875), and Save on a comment on the diff and the arrow that sends a typed answer (#2878). Each takes what you typed and hands it back, saying it couldn't be sent.
- **Across a protocol break with a paired hub, the app says whether the hub or the app needs updating.** When the hub is the older side, the app names the hub's machine, gives both releases, and says to update Roundhouse there. The app keeps trying that hub, so it connects once someone updates it.

  **A paired hub older than the app.**

  ![Studio needs updating](screens/hub-older.png)

- **When the app is the older side, it offers its own update.** It gives both releases. Restart to update installs an update that's already downloaded. Otherwise Check for updates looks for one, and the app says when nothing newer was found. A build that doesn't update itself says to update Roundhouse on this Mac, with Try again. The iPhone app says to update Roundhouse on the iPhone.

  **The app's update is downloaded.**

  ![Roundhouse on this Mac needs updating, with Restart to update](screens/app-older-ready.png)
