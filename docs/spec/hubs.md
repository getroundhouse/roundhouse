# Paired hubs

- **A network client pairs with a hub using a single-use link.** On the hub's machine, `roundhouse device pair` prints a link and QR code. The link expires after ten minutes and pins the hub's public key before sending the code. Pairing adds the device's own key to the hub's list of clients, and the hub admits it by that key from then on, keeping no secret of the device's. *Unconfirmed.*
- **The hub's machine controls access.** `roundhouse device list` lists the devices that paired, and not the clients on the hub's machine, which the hub admits without pairing, and `roundhouse device revoke NAME-OR-ID` revokes one and closes its connections. *Unconfirmed.*
- **A paired device can do what you can in the app,** including pairing and revoking devices and stopping, restarting and updating the hub, since it's listed in the same file as the clients on the hub's machine. It can update a hub installed as a service, as `updates/updating-a-hub.md` says. It can change the hub's settings and its accounts. It can open a workspace's terminals, which are a shell on the hub's machine, so pairing a device trusts it with that machine.
- **A paired device reaches its hub wherever both have the internet,** through a relay until a direct path forms, as a worker does. Workspace state stays on its hub. A hub with a paired device reaches its relay as it starts, and one with none reaches it when it makes a pairing link. *Unconfirmed.*
- **A hub's workers on another provider's machines reach it through a relay,** and over a direct path once one forms. The hub uses the relays Roundhouse runs, as [its record](../decisions/hubs-use-roundhouse-relays.md) says. If `ROUNDHOUSE_RELAYS` on its machine names others, as comma-separated `https://` or `http://` URLs, it uses those instead. A hub whose `ROUNDHOUSE_RELAYS` names something that isn't a relay's URL doesn't start, rather than use relays it wasn't told. It reaches a relay only once it gives a worker on another machine a ticket, or has a device paired or pairing, so a hub whose workspaces are all on its own machine and has no device reaches none. *Unconfirmed.*
- **A peer that stops responding cannot hold connection setup or a write forever.** A device that's pairing has ten seconds from connecting to say its code. An app's dial to a paired hub, with its hello, has twenty seconds, and a dial that doesn't finish is dropped and tried again. Each write an app makes to a paired hub has ten seconds, after which it closes the connection and releases pending requests. A hub's writes to a client that has stopped reading back up only that client's own connection. An idle connected client can keep waiting for events. *Unconfirmed.*
- **A client whose connection goes connects again by itself, unless only a person can fix what stops it.** The desktop app and the iPhone app follow one rule, for this machine's hub and a paired one alike. A connection that goes is made again at once. A failed try is tried again after a second, then after twice as long as the last wait, up to 30 seconds. Meanwhile the iPhone app says it's trying, and the desktop app shows why the last try failed. A new connection that hasn't caught up on the hub's records within 10 seconds is dropped and tried again, and one that closes before it has is tried again at once. A hub that doesn't list the device's key, or that's ahead of the app across a protocol break, isn't tried again until someone asks. A desktop app that can't get its key from the system's credential store doesn't try again until then either. Nor is this machine's hub tried again when the desktop app can't start it, is across a break from it, or someone stopped it with Stop Hub, as `menus.md` says. In each of these cases, the desktop app says why, with what to do about it, such as Try again or Pair again. In those cases, the iPhone app tries again when it comes back to the front. A paired hub that's behind the app across a break is tried again by itself, so the app connects once that hub is updated. So is a service installed to run this machine's hub that's stopped. The app connects once it's started, however it's started, as `updates/no-hub.md` says. *Unconfirmed:* that failing to follow the hub's records is tried again unless it's one of those, and that a connection dropped for not catching up waits a second before the next try. *Unconfirmed:* that asking to connect drops any connection there is and starts the waits over.
- **While a new connection catches up on the hub's records, the app sends the hub nothing it's asked, as with no connection,** so nothing is done to what the hub's first list is about to replace. *Unconfirmed.*
- **Without a connection that has caught up, what sends something typed waits, and a click says it couldn't.** Send, Save on a comment on the diff and the arrow that sends a typed answer are off, and what's typed stays where it is, so nothing typed is taken and handed back. A rename, and an edit of a queued prompt, stay open with what's typed. Stop, deleting a comment and closing a terminal's tab say they couldn't, and can be pressed again, since nothing is lost. *Not built:* the iPhone's Send, a comment's Save and a typed answer's arrow take what's typed and hand it back, saying it couldn't be sent.
- **Across a protocol break, the app says whether the paired hub or the app itself needs updating.** It never shows the hub's own refusal. It never says how the hub is updated, since it can't tell whether that hub is a service, or the app's on its machine, or started by hand. When the hub is older, the app names the machine, says both releases, and says to update Roundhouse there.

  **A paired hub older than the app.** *Unconfirmed.*

  ![Studio needs updating](screens/hub-older.png)

  A hub that doesn't say its release is always the older one, since it's from before hubs did, so the app says so without the hub's release.

  **A paired hub older than the app, which doesn't say its release.** *Unconfirmed.*

  ![Studio needs updating, with no release](screens/hub-older-unsaid.png)

- **When the app is the older one, its main button is its own update.** It says both releases. `Restart to update` installs an update that's downloaded, `Check for updates` looks for one, and it says so if nothing newer was found. A build that doesn't update itself says to update Roundhouse, with Try again. The iPhone app says only to update Roundhouse on the iPhone.

  **The app's update is downloaded.** *Unconfirmed.*

  ![Roundhouse on this Mac needs updating, with Restart to update](screens/app-older-ready.png)

  **It's checking for an update.** *Unconfirmed.*

  ![Roundhouse on this Mac needs updating, while it checks](screens/app-older-checking.png)

  **It found nothing newer.** *Unconfirmed.*

  ![Roundhouse on this Mac needs updating, with nothing newer found](screens/app-older-nothing-newer.png)

  **A build that doesn't update itself.** *Unconfirmed.*

  ![Roundhouse on this Mac needs updating, with Try again](screens/app-older-not-updating.png)
