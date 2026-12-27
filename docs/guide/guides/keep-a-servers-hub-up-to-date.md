# Keep a server's hub up to date

A hub [installed as a service](../get-started/install.md#a-hub-installed-as-a-service), such as one on a server, updates itself, so it keeps up with releases with nobody looking after it. It waits until nobody is using Roundhouse with it, so it doesn't restart while you work.

## Choose a channel

Choose the hub in the [hub switcher](connect-another-hub.md) and open **Settings → Hub settings → Updates**. The hub starts on **Stable** for fewer, more predictable updates. Choose **Edge** to get every change as soon as it ships. The [release channel](../reference/updates.md#choose-a-release-channel) applies to everyone on the hub, independently of your app’s channel.

![A service on Edge with automatic updates on](../../spec/screens/settings-hub-updates.png)

## When it updates

The hub looks for a newer release as it starts, and every 10 minutes. Once it has found one, it updates as soon as no app or command connected to it is in use, and restarts on the new release.

- **The app is in use on the hub it shows, while its window is open and you've used its computer in the last half hour.** A window behind others, or minimised, still counts. Another hub you've chosen in the [hub switcher](connect-another-hub.md) doesn't, so it can update while you work on this one. Neither does the app in the menu bar or the system tray, or on a computer that's asleep. On Linux, which can't tell when you last used the computer, the app is in use while its window is open. The hub's own machine counts as any other does.
- **The iPhone app is in use while it's on screen.**
- **A `roundhouse` command is in use until it ends,** such as `roundhouse device pair` while it waits for a device.
- **Agents at work don't hold it back.** They keep going through the restart.
- **Updating closes every [browser session](../concepts/the-browser.md#each-workspace-has-its-own-session),** so an agent that had signed in to a site signs in again.

The app connects again by itself once the hub has restarted.

## Update it now, or turn it off

While you're using the app, a hub that has found a release waits, and the card at the bottom of the sidebar says `Hub update ready`. `Update hub` updates it at once. Choose **Check for updates** on the hub’s Updates page to look for a release. To check and install in one step, run `roundhouse hub update` on the hub's machine as the user it runs as. The hub checks again even if `roundhouse hub status` showed no newer release. It installs the newest release it can use.

To have the hub wait for you to update it, turn updating itself off, in either of two places:

- **In the app,** choose the hub in the [hub switcher](connect-another-hub.md), open **Settings → Hub settings → Updates**, and turn off **Update automatically**. The switch shows only for a hub installed as a service, since the app updates the hub it starts, and leaves alone a hub you run yourself.
- **As you install the hub,** add `--auto-update=false`, which suits a server a script sets up:

```sh
curl -fsSL https://getroundhouse.dev/hub/install.sh | sh -s -- --auto-update=false
```

`sudo roundhouse hub install --auto-update=false` does the same, and `--auto-update=true` turns it on again. Installing again without either leaves the setting as it was. Installing again also stops any agents at work, so use the switch in the app if the hub is already installed.

## If the app can't connect afterwards

While a device is away, such as a laptop left shut for a week, the hub can move further ahead than that device's app. If the two are too far apart to connect, Roundhouse tells you this app needs updating. Choose **Restart to update**, or **Check for updates** if nothing is downloaded yet, and the app connects again by itself. [When it cannot connect](connect-another-hub.md#when-it-cannot-connect) says more.

The iPhone app doesn't update itself, so it stays cut off until you build it again from a newer checkout.
