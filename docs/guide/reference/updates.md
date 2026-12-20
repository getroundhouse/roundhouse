# Updates

The app updates itself, and updating never stops a running agent unless you choose to.

## What an update does

1. **The app downloads an update in the background.** Copper dots and a percentage at the bottom of the sidebar show how much has arrived. The app verifies the download before the `Update ready` card appears.
2. **Choose `Restart to update` or quit Roundhouse.** If Roundhouse stays in the menu bar or system tray when you close its window, choose Quit Roundhouse from its menu there. While the button says `Preparing to restart`, the app saves pending changes and waits for the local hub to finish setup scripts and requests.
3. **The new version starts the hub again.** `Restart to update` also opens the window. Quit leaves the window closed. Each running agent carries on with its original worker. Restarting the hub closes [browser sessions](../concepts/the-browser.md#each-workspace-has-its-own-session), so an agent may need to sign in again.
4. **Each workspace moves to the new version by itself,** once nothing is at work in it.

**Stop Hub and Quit** stops the agents and installs the update with the hub left off. A desktop update leaves a hub on another machine, a service and a hub you started by hand alone.

Right after two changes close together in how the hub talks to its agents, an update comes in two steps, so neither stops an agent. The first is the version just before the second change, and once every workspace has moved to it, the newest version downloads by itself, to install the next time you quit or restart to update.

![An update, downloaded and ready](../../spec/screens/update-ready.png)

Nothing about an update arriving or finishing by itself is a dialog or a notification, since every merge publishes one. The one dialog is the one you ask for, before `Restart now` stops agents.

## A chat on a new version

A chat says where its agent moved to a new version, with a rule across it, such as `Roundhouse chat worker updated from 0.9.0 to 1.0.0`. The rule is where the agent next starts, so everything under it ran on the new version. A chat nobody goes back to says nothing.

![A prompt sent once the app had updated, whose agent started on the new version](../../spec/screens/updated.png)

Until a workspace has moved, the card its name opens in the header says which version it's on.

An update leaves the prompt cache as it was, so a chat moved to a new version writes nothing again unless its cache expired meanwhile.

## What's kept through a restart

Restarting to update loses nothing that's reached the hub: what's typed and attached in every composer, an answer being typed to a question, a comment being written, and what's in the new-workspace dialog. When the app reopens, it connects to the hub you last used. You can switch hubs in the top left while it connects. Your sidebars and last workspace return once the hub sends the current workspace list.

If the hub hasn't confirmed a save, Roundhouse asks before restarting. Choose `Keep working` to give the save more time. Choosing `Restart` can lose the unsaved changes.

## Checking by hand

Check for Updates looks right away: in the question mark's menu at the bottom of the sidebar, or as Check for Updates… in the app menu, or in Help on Windows and Linux. Otherwise the app looks when it opens, and every 10 minutes. If nothing is newer, `Up to date` shows at the bottom of the sidebar, in the build's place, for a few seconds. A newer version shows as its card, and a problem as [below](#problems).

## When the card says Finishing update

A hub from before agents could outlive a restart still has to wait for its agents, and for its terminals, since restarting it ends their shells. Then the card says `Finishing update`, and how many agents it's waiting on and how many terminals are open, such as `1 terminal is open`, or `Waiting on other work` when what it waits for is a setup script.

![The card while an update finishes](../../spec/screens/finishing-update.png)

- **An agent waiting on you never finishes by itself,** so the card says that apart, as `1 agent is waiting on you`.
- **`Waiting on other work` is a setup script, or something still under way,** such as creating or archiving a workspace. The app on another device, or the command line, being connected doesn't hold the update up. The app connects again once the hub has restarted.
- **`Restart now` restarts the hub without waiting,** which stops those agents, and ends those terminals. A dialog asks first, and says how many. Each stopped agent picks up its conversation at its next prompt.

## A hub installed as a service

A hub [installed as a service](../get-started/install.md#a-hub-installed-as-a-service) updates itself once nobody is using the app or a command with it. It looks for a newer release as it starts, and every 10 minutes. Where it runs workspaces on another provider's machines, it takes a release only once that release's worker is published for them, which can be some minutes after the release. While someone is using it, the card says `Hub update ready`, and `Update hub` updates it at once. The hub downloads the release, checks it, and restarts on it, and agents at work keep going. The card says `Updating hub` during the download and `Reconnecting` while the hub restarts. Your workspace stays open. You can keep typing and [send when the hub is back](../guides/connect-another-hub.md#when-it-cannot-connect).

![The card once a hub on another machine has found a newer release](../../spec/screens/hub-update-ready.png)

On the hub's machine, run `roundhouse hub update` with the build that came with the running hub. [Keep a server's hub up to date](../guides/keep-a-servers-hub-up-to-date.md) says when the app counts as in use, and how to have the hub wait for you instead.

When you choose `Update hub` or run `roundhouse hub update`, the hub may have found a newer release since you last checked `roundhouse hub status`. Once the download starts, the hub sticks with that release even if you ask again.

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

The bottom of the sidebar shows which build is running. While the app checks for updates, downloads one or shows a problem, you can still find the build in About Roundhouse. Give it when you [report a bug](../help/troubleshooting.md#report-a-bug).

At its end are two buttons. The question mark's menu has Check for Updates, and Changelog, which opens what each version changed, on GitHub. The gear opens Settings, as `Cmd-,` does.

A hub you run yourself is left alone. The build line shows its version beside the app's, as `1.0.0 · hub 0.9.0`.
