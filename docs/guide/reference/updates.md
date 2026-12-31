# Updates

The app updates itself while agents keep working. On a Mac, allow [background activity](../concepts/the-hub.md#background-activity-on-a-mac) first or macOS may stop them when the app restarts.

## Choose a release channel

Click the app version at the bottom of the sidebar or open **Settings → App settings → Updates**. The page shows the installed version and the last check. Open **Release channel** to choose how often you get updates.

- **Stable** gives you fewer, more predictable updates. Everyone starts here.
- **Edge** gives you each change as soon as it ships.

![The app’s Updates page on Stable](../../spec/screens/settings-updates.png)

Roundhouse checks the new channel right away. If you switch to Stable while you’re ahead of it, you keep your current version until Stable has a newer one. An update waiting for you to restart on the previous channel no longer installs when you quit.

The app and the hub it starts update together. A hub installed as a service has its own choice under **Hub settings → Updates**. That choice applies to everyone who uses the hub. An update the hub has already started installing finishes even if someone changes the channel.

## Machine providers

Machine providers can update independently of Roundhouse. The hub checks for a compatible version each time it starts a provider. Changing channels leaves running providers alone.

Providers follow the hub’s channel. For the hub the app starts, choose the app’s channel. A hub you start by hand uses Stable. If you use Edge and a provider offers only Stable, you get its Stable releases.

The hub keeps a newer compatible version you already have. If you supply a local program, you update it yourself.

## What an update does

1. **The app downloads an update in the background.** Copper dots and a percentage at the bottom of the sidebar show how much has arrived. The app verifies the download before the `Update ready` card appears.
2. **Choose `Restart to update` or quit Roundhouse.** If Roundhouse stays in the menu bar or system tray when you close its window, choose Quit Roundhouse from its menu there. The app saves pending changes and waits for the local hub to finish setup scripts and requests. If that takes a moment after you choose `Restart to update`, the card says `Preparing to restart`.
3. **The new version starts the hub again.** `Restart to update` also opens the window. Quit leaves the window closed. Each running agent carries on with its original worker. Restarting the hub closes [browser sessions](../concepts/the-browser.md#each-workspace-has-its-own-session), so an agent may need to sign in again.
4. **Each workspace moves to the new version by itself,** once nothing is at work in it.

**Stop Hub and Quit** stops the agents and installs the update with the hub left off. A desktop update leaves a hub on another machine, a service and a hub you started by hand alone.

Right after two changes close together in how the hub talks to its agents, an update comes in two steps, so neither stops an agent. The first is the version just before the second change, and once every workspace has moved to it, the newest version downloads by itself, to install the next time you quit or restart to update.

![An update, downloaded and ready](../../spec/screens/update-ready.png)

Roundhouse shows updates in the sidebar without interrupting you. The one dialog is the one you ask for, before `Restart now` stops agents.

## A chat on a new version

A chat says where its agent moved to a new version, with a rule across it, such as `Roundhouse chat worker updated from 0.9.0 to 1.0.0`. The rule is where the agent next starts, so everything under it ran on the new version. A chat nobody goes back to says nothing.

![A prompt sent once the app had updated, whose agent started on the new version](../../spec/screens/updated.png)

Until a workspace has moved, the card its name opens in the header says which version it's on.

An update leaves the prompt cache as it was, so a chat moved to a new version writes nothing again unless its cache expired meanwhile.

## What's kept through a restart

Restarting to update loses nothing that's reached the hub: what's typed and attached in every composer, an answer being typed to a question, a comment being written, and your draft in **New workspace**. When the app reopens, it connects to the hub you last used. You can switch hubs in the top left while it connects. Your sidebars and last workspace return once the hub sends the current workspace list.

If the hub hasn't confirmed a save, Roundhouse asks before restarting. Choose `Keep working` to give the save more time. Choosing `Restart` can lose the unsaved changes.

## When the app says Updating hub

Some updates change how the hub stores your workspaces and chats. The hub can't do anything else until that's done, which can take minutes for one that holds a lot. The app shows how far it has got once it knows, then opens your last workspace.

![The app while the hub on this Mac updates](../../spec/screens/hub-updating.png)

If the hub's computer runs out of disk space, the app says so. Free some up and choose **Try again**, which carries on from the last step that finished. Nothing is lost.

If the hub is from a version too old to update directly, the app names the release to install and open first.

## Checking by hand

Choose **Check for updates** in **App settings → Updates**. You can also check from the question mark at the bottom of the sidebar, the app menu on Mac or Help on Windows and Linux. Otherwise the app looks when it opens, and every 10 minutes. If nothing is newer, `Up to date` shows at the bottom of the sidebar, in the build's place, for a few seconds. A newer version shows as its card, and a problem as [below](#problems).

## When the card says Finishing update

The card says `Waiting on other work` while the local hub finishes a setup script or handles a request. The app reconnects when the hub restarts. Agents and terminals keep running.

![The card while an update finishes](../../spec/screens/finishing-update.png)

If the update is stuck, choose **Restart now**. Roundhouse asks before stopping the hub. Confirming cuts off work still under way, stops agents and ends terminals. Each stopped agent picks up its conversation at its next prompt.

## A hub installed as a service

A hub [installed as a service](../get-started/install.md#a-hub-installed-as-a-service) updates itself once nobody is using the app or a command with it. It looks for a newer release as it starts, and every 10 minutes. Where it runs workspaces on another provider's machines, it takes a release only once that release's worker is published for them, which can be some minutes after the release. While someone is using it, the card says `Hub update ready`, and `Update hub` updates it at once. The hub downloads the release, checks it, and restarts on it, and agents at work keep going. The card says `Updating hub` during the download and `Reconnecting` while the hub restarts, then `Updating hub` again if the update [changes how it stores things](#when-the-app-says-updating-hub). Your workspace stays open. You can keep typing and [send when the hub is back](../guides/connect-another-hub.md#when-it-cannot-connect).

![The card once a hub on another machine has found a newer release](../../spec/screens/hub-update-ready.png)

On the hub's machine, run `roundhouse hub update` with the build that came with the running hub. [Keep a server's hub up to date](../guides/keep-a-servers-hub-up-to-date.md) says when the app counts as in use, and how to have the hub wait for you instead.

`roundhouse hub status` shows the last check. `roundhouse hub update` checks again right away, including whether the workers it needs are available. Once a download starts, both `Update hub` and the command keep that release even if you ask again.

If the connection drops before you get a reply, the update may still have started. Roundhouse won’t repeat the request automatically. Run `roundhouse hub status` on the hub’s machine to check before trying again.

## Problems

If the app and a running hub can no longer talk to each other after a manual install, use a compatible build on the hub's machine to stop it. Stopping the hub ends running agents. Open the updated app again to start its own hub. For a service, [update it on its machine](../guides/keep-a-servers-hub-up-to-date.md).

A problem updating shows in the build's place at the bottom of the sidebar. Point at it for all of what it says, and the detail.

| It says | What happened |
|---|---|
| `Update refused` | The download isn't the one the release was signed as. It's red, since it may be tampering |
| A note that the server can't be reached | Shown only once it has lasted a day, or if you checked by hand |
| A note to move the app | macOS is running it from where it was downloaded. Move it to Applications |

## The build line

The number at the bottom of the sidebar is the app version, whichever hub you’re using. Click it to open the app’s Updates page. While the app checks for updates, downloads one or shows a problem, you can still find the build in About Roundhouse. Give it when you [report a bug](../help/troubleshooting.md#report-a-bug).

At its end are two buttons. The question mark's menu has Check for Updates, and Changelog, which opens what each version changed, on GitHub. The gear opens Settings, as `Cmd-,` does.

To see the version of a service or a hub you started by hand, choose the hub and open **Settings → Hub settings → Updates**. If you started it by hand, install a newer version on that computer to update it.
