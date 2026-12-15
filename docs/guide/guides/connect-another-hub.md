# Connect to another machine's hub

Use the hub switcher above Home in the sidebar to choose this device or a saved hub. The workspace list, chats and changes belong to the selected hub. Switching leaves agents running on their own machine, preserves each hub's open panes and drafts in the window, and shows how many workspaces need a look on background hubs.

Press `Ctrl-Backtick` to cycle through hubs in the switcher's order, or hold `Ctrl` and press a number to [jump to a hub](../reference/keys.md#hubs). On Windows and Linux, use `Alt` instead of `Ctrl`.

The first ten hubs have numbered shortcuts. The switcher shows a checkmark in place of the current hub's shortcut. You can also type `> hub` in the [palette](search.md) to see the cycling shortcuts or switch by name.

To add a [project](../concepts/projects.md) to the other machine's hub, click **Add project** and choose one or more repositories its GitHub accounts can see. The hub manages its clones. A folder on the other machine can be added only in the app there, since this machine can't see its folders. A background hub's dialogs wait until you switch back to it.

## Pair once

1. Install a build with pairing support on both machines. Keep the hub's machine awake and online. Both machines reach each other through a relay, so they need the internet, and no VPN or open port.
2. On that machine, open the hub switcher and choose **Pair a device with this Mac…**, then **Copy link**.
3. On this machine, open the hub switcher and choose **Connect another hub…**.
4. Paste the `roundhouse://pair?…` link, check the previewed hub name, and choose **Connect**.

The link expires after ten minutes and works once. Once this machine connects, the other machine's dialog confirms the paired device by this computer's name. A paired device can do what you can in the app on the hub's machine: work in its workspaces, change the hub's settings and accounts, and open a terminal there. A device paired by key can also stop, restart and update the hub, and pair and revoke other devices, as you can there. So share a link only with a device you trust with that machine. The app saves the connection and returns to the selected hub when reopened. The hub knows this app by its key, which stays in the operating system's credential store, the one the app dials its own machine's hub with.

Choose **Create new link** if the link expired before a device connected. Each link keeps its own expiry; creating another does not invalidate earlier links. You can also generate a link and QR code from a terminal on the hub's machine with `roundhouse device pair`.

## When it cannot connect

The selected hub shows **Offline**, **Access revoked** or **Update required** in the switcher, and explains why in place of the workspace when none is open. The app tries again by itself, at once and then after longer and longer waits, up to 30 seconds, without closing a workspace that's open. Only **Access revoked** waits for you, and **Update required** does when it's this app that needs updating. Check that the other machine is awake, its hub is running, and both have the internet.

**Access revoked** means the hub doesn't list this computer, because it was revoked. Choose **Pair again…** to paste a fresh pairing link. **Update required** means this app and the hub's Roundhouse are too far apart to connect, and the app says which one to update:

- **The other machine needs updating.** Update Roundhouse there. If its app is open, choose **Restart to update**. If its hub is [installed as a service](../reference/updates.md#a-hub-installed-as-a-service), it updates itself once nobody is using it, unless that's turned off. To update it now, run `roundhouse hub update` on that machine, more than once if it's several updates behind. This app reconnects by itself.
- **This app needs updating.** Choose **Restart to update**, or **Check for updates** if nothing is downloaded yet.

You can't restart another machine's hub from here.

Pairing again with the same hub reconnects the existing view, including drafts waiting to be saved. A hub that's a different machine creates a separate saved hub.

## Revoke a device

On the hub's machine, run `roundhouse device list`, then `roundhouse device revoke NAME-OR-ID`. The list holds the devices you paired, and not the app and command line on the hub's own machine, which the hub admits without pairing. Revoking closes that device's connections at once and prevents it from reconnecting, until it pairs again. It does not stop the hub's agents.
