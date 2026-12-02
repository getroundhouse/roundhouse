# Updates

What someone using the desktop app sees when it or its hub updates, or when there is no hub to reach.

- **Updating never stops running agents unless you choose to.** An update looks like this:
  1. The app downloads an update in the background and installs it when you quit, without relaunching. While the app keeps running in the menu bar, that's the item's Quit, as `menus.md` says, since closing the window and ⌘Q leave the app running. Everything shows as before, and running agents keep going on the old hub. *Unconfirmed:* `Restart to update` installs it sooner, and opens the app again.
  2. Once the app is on the new version, it restarts the hub at once, even with agents at work and while you're using the app. That stops nothing: each agent carries on where it was, on the version it started with, and the workspace stays on screen through it. Waiting until nothing is running would mean never, since someone at work keeps starting agents. It waits only for a setup script that's running to finish.
  3. Each workspace moves to the new version by itself, once nothing is at work in it. Until then, the card its name opens says which version it's on, and each of its chats says where its agent next starts on the new one, as "A chat on a new version" below shows.
  4. Only a real protocol break shows a screen, with how many agents are running and a way to restart the hub.

  Right after two breaks close together in how the hub talks to its workers, an update comes in steps. The app takes the last version before the second break, which can still talk to the agents at work on the version before the first, so it stops none of them, and once each workspace has moved to it, as step 3 says, the newest downloads, to install at the next quit or `Restart to update`. *Unconfirmed:* that the newest downloads as soon as the last workspace has moved, rather than at the next look.

  An app that's far behind also steps through the oldest release a newer one updates from, which can migrate its hub's database, on every platform. For example, an app on 0.1.250, where 0.1.320 updates from 0.1.300 and nothing older, takes the newest release before 0.1.320 first, and 0.1.320 at the next look after that. The hub's database is from the hub's own release, which can be older than the app's while the hub waits to restart, so the app steps from the older of the two. Until the app has heard from this computer's hub, which it does a moment after it opens, it doesn't know the hub's release, so it takes no release that says the oldest release it updates from, and an update that installs at a quit before then is never one the hub's database is too old for. A hub across a protocol break still says its release, so an app a break behind its hub takes the update it needs. The exception is a hub that has failed to start, before or after the app heard from it. Then the app goes by its own release alone, so a release that fixes a broken hub still arrives. If the hub's database is older than that release's floor, the release's hub refuses it and leaves it untouched. *Unconfirmed.*
- **A hub from before agents could outlive it waits for them, and you can restart it yourself rather than wait.** Restarting one of those stops its agents, so the app restarts it only once nothing is running, as it did before. While the hub is older than the app and wasn't started by hand, the app offers to restart it, and says how many agents, setup scripts and terminals that would stop, since a terminal's shell runs beside the agents and stops with them. *Unconfirmed:* terminals. Each stopped agent picks up its conversation at its next prompt. *Unconfirmed:* `Restart now`, at the bottom of the sidebar, does it, as "The build line" below shows.
- **A workspace stays on screen while the app connects to a hub again,** whether the app is restarting the hub or the hub went away. What's typed meanwhile is kept, since that's often the moment someone starts their next prompt. Send and Enter wait until the hub is back, and what's typed stays in the composer, because a hub that's being stopped would take the prompt and then cut its agent off. The app only says "Connecting…" when there's nothing to show yet. *Unconfirmed:* that Enter waits, rather than sending once the hub is back.
- **An older hub keeps working.** The app hides or disables what it doesn't support, and only a real protocol break stops it.
- **The app manages one hub, and leaves every other to whoever runs it, wherever it runs.** The hub the app manages is this computer's while no service is installed for its data directory: the app starts it when it's needed, restarts it, updates it with itself and can stop it. Every other is a hub you manage: one installed as a service, one someone runs themselves, even on the same Mac, and any hub on another machine. The app connects to it and says when it's older, and only its admins stop it. A hub installed as a service updates itself when someone using a client says, as "A hub installed as a service" below says. The app never starts, restarts or stops a hub you manage, but for Start on a stopped service, as "When there's no hub" says. There's one data directory for each user, and one hub for each data directory, so `roundhouse hub install` hands the app's hub to you, with its workspaces and chats, since nothing moves, and `hub uninstall` hands it back. A hub the app started that's running on that data directory would hold it, so the service's couldn't start, so install stops it once the service is defined, as `roundhouse hub stop` does, starts the service, and says it's installed only once the hub that answers is the service's, as the owner decided on 2026-11-28. A hub someone started by hand is theirs, so install refuses while one runs there, and says so. Not chosen: refusing while the app's hub runs.
- **A problem updating says so in the version's place at the bottom of the sidebar,** with all of what it says and the detail on a card above it on hover, since a long one is cut short before the buttons, until a later check works. A feed or package that isn't the one the release workflow signed says "Update refused" at once. Not reaching the update server only shows once it has lasted a day, since being offline for a while is ordinary, unless you check for updates yourself. An app that can't replace itself where it is says so when it opens, and one that macOS runs from where it was downloaded asks to be moved to Applications. *Unconfirmed.*

  **An app that macOS runs from where it was downloaded, asking to be moved to Applications. Its words are cut short before the buttons, and all of them show on hover.** *Unconfirmed.*

  ![Asking to be moved to Applications](screens/update-translocated.png)

  **An update refused, in red, since it isn't what the release workflow signed. Its words are cut short too.** *Unconfirmed.*

  ![An update refused](screens/update-refused.png)

- **Nothing about updating is a native dialog.** Checking for updates answers in the sidebar, and an update you asked for shows as the same card as one that downloaded by itself. Before restarting the app would lose what's typed, the update's card asks, in its own place. Before restarting now would stop agents, a dialog of the app's own asks, over the window.
- **Check for Updates… in the app menu, and Check for Updates in the question mark's menu at the bottom of the sidebar, look right away,** rather than waiting for the next look, which comes when the app opens and every 10 minutes. The sidebar says it's checking, in the version's place, beside a ring whose light goes round as a running task's does, until the look finishes, and that's said over a problem already showing, since whoever checked is waiting on it. A newer version shows as its card. What went wrong shows as a problem at once, even not reaching the update server, because you asked. Otherwise "Up to date" shows in the version's place for a few seconds, with a tick. A build that doesn't update itself says so the same way, and one that can't update where it is already says why. Whatever's in the version's place, the line stays as tall, so nothing in the sidebar moves as a check starts and ends, and words too long for it are cut short before the buttons, with all of them on hover. *Unconfirmed.*

  **The sidebar saying it's checking, in the version's place.** *Unconfirmed.*

  ![Checking for updates](screens/checking-for-updates.png)

  **What a check that found nothing newer says, for a few seconds.** *Unconfirmed.*

  ![Up to date](screens/up-to-date.png)

## The build line

The bottom of the sidebar shows which build is running, faint, since a bug report has to say which code it came from, and only brings up the hub when it isn't the app's build. While an update has something to say, a card with the app's icon sits over that line, saying where it's got to and what to do next, and the line stays, so its buttons are where they always are. An info mark in its corner says more on hover, in a box just above the card and as wide as it: which version it's updating from and to, as its heading, then what that means for what's running. Nothing about an update arriving or finishing by itself is a modal or a notification, since every merge publishes one. The one dialog is the one you ask for, before `Restart now` stops something. *Unconfirmed:* all of this section, and each screen in it.

- **The build line ends with two buttons, a question mark and then a gear,** faint until the pointer is on one. The question mark's menu has Check for Updates, then Changelog, and is where help goes as there's more of it. It opens upward, with its right edge at the button's, so it stays over the sidebar. Changelog opens the history of `main` on GitHub, newest first, since every merge is published as the next version. *Not built:* a page of the changelog, and one that starts at the version that's running. The gear opens Settings, as `Cmd-,` does, which its tooltip says. *Unconfirmed.*

  **The question mark's menu, open over the sidebar.** *Unconfirmed.*

  ![The question mark's menu](screens/help-menu.png)

- **An update is downloaded.** The card says "Update ready" with the version, and `What's new` beside it, a link to a page of what the version changes. It's only on this card, since that's when someone is deciding to take the update. *Not built:* the page, so the link opens nothing. `Restart to update` is the card's main action. That installs it and opens the app again, and agents keep running, since the hub outlives the app. Quitting installs it too. What's typed and attached in a composer isn't lost, since the hub keeps it, as `chats.md` says, and nor is an answer being typed to a question, or a comment being written, as `diff.md` says, or what's in the new-workspace dialog, as `workspaces.md` says. So restarting first waits up to two seconds for what's still on its way there, such as a file just attached, as quitting does. Anything else not sent would be lost, such as what the hub didn't take in time, like a prompt still on its way, so the card asks first when there is: its title becomes "Restart to update?", it says how many chats and comments have something it would lose, and `Keep working` and `Restart` take its button's place. The question holds nothing else up, so more can be typed while it asks, and `Restart` asks again if more would be lost than it said.

  **The card once an update is downloaded, with What's new and Restart to update.** *Unconfirmed.*

  ![Update ready](screens/update-ready.png)

  **The card asking first, when restarting would lose a comment that hasn't been sent.** *Unconfirmed.*

  ![Asking before restarting to update](screens/restart-to-update-question.png)

- **The app has updated, and a hub from before agents could outlive it is still running them.** Any other local hub has restarted by then, so the update is done, and no card shows, unless it's waiting for a setup script to finish. Then the card says "Finishing update" and "Waiting on other work", and the app goes on using that hub until it has gone. *Unconfirmed.* For one of these, the card says "Finishing update" and how many agents it's waiting on, and how many terminals are open that restarting it would end, such as "1 terminal is open", since a terminal never ends by itself, so it's clear what to close. It says "Waiting on other work" when what's left is a setup script, or a request still under way, such as creating or archiving a workspace, and the app restarts the hub as soon as that's done. Another client that's only connected doesn't hold it up, since it loses nothing, while waiting on it would keep the update waiting for as long as it stays open. The app on another device connects again to the next hub, and the command line, following a chat with `attach`, stops and says where to pick it up again. An agent waiting on its pull request doesn't hold the update up, and isn't counted, since the new hub goes on with the wait and starts the agent again once it ends. *Unconfirmed.* An agent that asked you something, or wants an approval, holds the update up too, and never finishes by itself, so the card says that apart, as "1 agent is waiting on you", or after the rest, as "Waiting on 1 agent. 1 more is waiting on you." Otherwise the update looks stuck, since nothing in the sidebar shows as working.

  `Restart now` is a quiet button, since it stops them, and a dialog asks first, over the window: "Restart now?", what that stops, such as "This stops the 1 agent still running on the previous version. The agent picks up its conversation at its next prompt.", and `Not now` and `Restart now`. `Not now` closes it and changes nothing, so the update still finishes by itself. More can start while it asks, so `Restart now` asks again if more would stop than it said. When what's left is a request under way, the dialog says that restarting cuts that off, rather than that it stops agents. With nothing using the hub at all, `Restart now` restarts at once, without asking. The dialog doesn't hold up the update finishing by itself, and closes if it does.

  **The card while the update waits on an agent still running, with one more waiting on you.** *Unconfirmed.*

  ![Finishing the update](screens/finishing-update.png)

  **What the card's info mark says, in a box just above it.** *Unconfirmed.*

  ![What the update's info mark says](screens/update-details.png)

  **The dialog that asks before `Restart now` stops the agents still running.** *Unconfirmed.*

  ![Asking before restarting now](screens/finish-update-question.png)

- **A hub someone runs themselves is another build.** The version says so, as "1.0.0 · hub 0.9.0", and the app leaves it alone. Resting the pointer on it shows a card above it that says which is the hub's and which the app's, and that the app leaves the hub for whoever started it to update.

  **The build line with a hub someone runs themselves, on another version.** *Unconfirmed.*

  ![A hub someone runs themselves](screens/own-hub.png)

  **What the version says of a hub someone runs themselves, on the card above it.**

  ![What the version says of another hub](screens/own-hub-card.png)

- **A problem updating** shows in the version's place, muted, as the rule above says. A download that isn't what the release workflow signed is red, since it may be someone tampering with the update.

  **Not reaching the update server, in the version's place.** *Unconfirmed.*

  ![A problem updating](screens/update-problem.png)

  **What went wrong, on the card above it.**

  ![What went wrong updating](screens/update-problem-card.png)

## A chat on a new version

- **A chat says where its agent moved to a new version,** with a rule across it, drawn as a compaction's is, with an arrow rising out of a circle: `Roundhouse chat worker updated from 0.9.0 to 1.0.0`. It names Roundhouse, so it isn't taken for the agent's CLI or its model updating, and says both versions on one line. A new version brings the worker's new tools and fixes, so that's where they reach the agent, and a bug report has to say which version a turn ran on. What the agent was told when the chat began stays as it was, since its CLI keeps that with the conversation. The rule is where the agent next starts, above the prompt that started it, which is drawn where the agent read it, so everything under the rule ran on the new version, and a chat nobody goes back to says nothing. However many updates came before then, there's one rule, from the version the agent last ran on, and an agent started again on the same version, as after the Mac restarts, has none. An update leaves the API's cache of the conversation as it was, so the rule says nothing of it. A prompt that found it expired after all says so with its own rule, as `chats.md` says, since then it's the wait that cost it. *Unconfirmed:* the rule's mark, where it goes, and that it says nothing of the cache.

  **A prompt sent once the app had updated, under the rule saying its agent started on the new version.** *Unconfirmed.*

  ![A prompt sent once the app had updated, whose agent started on the new version](screens/updated.png)

- **A workspace still on the version before the app's,** whose name's card says which version it's on, and that it moves to the app's once nothing in it is at work, as `workspaces.md` says of the card. It's the only place that shows a workspace waiting to move. *Unconfirmed.*

  **The card of a workspace still on the version before the app's.** *Unconfirmed.*

  ![The card of a workspace still on the version before the app's](screens/workspace-card-moving.png)

## A hub installed as a service

A hub installed as a service, on a machine such as a server with no desktop app on it, updates only when someone using one of its clients says. A hub that ran ahead of its clients would cut off one that hasn't updated, as a hub left behind is cut off by them, so whoever is using them chooses when.

- **Each release publishes the hub as an archive,** for a Mac and for Linux on amd64 and ARM64, holding the daemon and `roundhouse`, which `roundhouse hub install` makes a service. The daemon is `roundhoused`, or on a Mac `Roundhouse Hub.app`, the bundle the app holds too, as [its record](../decisions/hub-bundle-on-a-mac.md) says. The feed lists it on the release's full package, with its size and checksums, under the feed's signature, so a hub checks the one it downloads as the app checks its package. The newest is also published as `Roundhouse-<channel>-hub.tar.gz`, by a name that stays the same, to install from. *Unconfirmed:* the names. *Not built:* the Linux workers a provider puts in its instances, in the Mac's archive, which wait on #600.
- **The hub reads the update feed as it starts and every 10 minutes after, and tells every client what it found,** so each of them shows the same: the newest release it would update to, if one is newer, and when it last read the feed. A read that fails leaves what the last one found, and says why, as the feed's signature not matching it, so a hub never takes a release the release workflow didn't sign. Only a hub that's a release reads it, so nothing built from a checkout reads the published feed. `roundhouse hub status` says what it found. *Unconfirmed:* what a read that failed shows.
- **The app shows the hub's update as it shows its own,** on a card over the build line, once the hub it's connected to has found a newer version: "Hub update ready", with the version, and `Update hub` as the card's main action. That version is the newest release the hub's workers can move to, and that updates from the hub's own, so the hub's update crosses one protocol break at a time and steps through the oldest release a newer one updates from, as the app's does. From when it's pressed until the hub is done, the card says "Updating hub", with no button. Why the update didn't go ahead, if it didn't, takes the version's place: the hub refusing it, or the update failing, which every client shows. `roundhouse hub update` does the same from a terminal on the hub's machine. *Unconfirmed:* the card's words.

  **The card once a hub installed as a service has found a newer release.** *Unconfirmed.*

  ![Hub update ready](screens/hub-update-ready.png)

- **The hub downloads the release, checks it, places it beside the one it runs, and restarts on it,** which the service starts it again on. It checks the archive's size and SHA-256 against the feed's, and that its daemon says it's that release, before anything runs it, so it never runs what the release workflow didn't sign. While it updates, every client says so. An update that fails leaves the hub as it was and says why, and can be tried again. The next hub removes the builds nothing runs from. *Unconfirmed:* that every client says it's updating, and what a failed update shows.
- **On a Mac, a service's hub runs from the bundle, so that macOS asks about it once, as Roundhouse Hub, and not again after an update.** macOS keeps an answer, such as that the hub may open files on an external drive, against the bundle's identifier, `dev.getroundhouse.hub`, where it keeps a plain program's against its path, and each build of a service's hub has a path of its own.
- **Updating the hub stops no agents,** as the app restarting its own hub stops none. Each agent carries on where it was, on the version it started with, and each workspace moves to the new version once nothing in it is at work, as above. The workspace stays on screen while the app connects again, and every other client of the hub connects again by itself. *Not built:* on a provider other than the local one, whose workers stop their agents when they lose their hub, so updating stops them.
- **Updating the hub doesn't wait for its other devices, or warn of them.** An update that crosses a protocol break cuts off any device still one break behind, which says "Update required" until its app updates itself, as each app does. Asking first would hold up whoever is updating for a device that may be sitting unused, and the device cut off gets back on by restarting. #2150 is to warn of it.
- **A hub a protocol break behind a device is updated on its machine,** by installing a newer release's hub there, as the guide says, since the device can't reach it to update it. That device's app says so where it shows that the hub needs updating.
- **Any paired device can update the hub,** since such a hub is used from other machines, as `hubs.md` says.
- **A command the hub's user types is run by the build their hub is on.** The hub updates itself, and the `roundhouse` its user types is the one the hub was installed with, which no update replaces. So that `roundhouse` starts the one of the build the service is on in its own place, with what was typed, and `roundhouse device pair` typed a month after installing is that build's. Left to the build it was typed from, a command would fall behind its hub, and two protocol breaks behind could only stop it, as `docs/principles/versions.md` says. The hub's build is also handed what the typed one can't take, such as a command added since, and it answers `--help` and `--version` as itself. `hub install` and `hub uninstall` are run by the build they're typed from, and so are `hub stop`, which works on a hub of any version, and what an installer or an updating hub runs of the build it's putting in place. Nothing is handed over as root, or in a data directory that isn't the caller's, since the hub's build is a program its user can replace. *Unconfirmed:* that `hub stop` stays with the build it's typed from, and that `--help` and `--version` are the hub's build's.
- **On a machine whose hub is installed as a service, the command line starts no hub for anyone but that hub's user, and says who it runs as.** A command acts on its caller's own hub. So typed by someone else, such as the administrator who installed the service, `roundhouse device pair` would start a second hub on that machine and pair a device with that one. Where the caller has no hub running, the command starts none. It says who the machine's hub runs as, and how to run the same command as them, such as `sudo -u agent -H roundhouse device pair`. Typed with `sudo` by the hub's own user, as on Linux, whose `sudo` gives root's home, it says to run it without `sudo`. `roundhouse hub status` says so too, where it would say that no hub is running. A hub the caller already has running is used as before, such as the one their app started, and so is one in a data directory they name with `ROUNDHOUSE_HOME`. The app, opened by someone else, still starts their own hub, since it manages one for each user.
- **A command refuses a data directory that isn't its caller's, as an administrator's own is to root under a Mac's `sudo`, which keeps their home.** A client lists its key in the data directory before it connects, and a hub it starts keeps everything there. Either would leave files the directory's user can't open, and their hub would then refuse every client. The command says whose the directory is, and to run it without `sudo`, or as that user. `roundhouse hub install` and `roundhouse hub uninstall` aren't refused, since an administrator runs them for another user's hub, and they act on no data directory of their caller's. *Unconfirmed.*

## When there's no hub

- **A hub installed as a service that someone stopped shows as stopped, and the app starts no hub in its place,** which would otherwise take the service's data until the machine started again. It shows as the app's own hub does once Stop Hub has stopped it, as `menus.md` says, and as the owner decided on 2026-11-28: a workspace that's open stays on screen, with a strip along the window's top that says the hub is stopped, with Start, or the pane, under the copper mark, with Start the hub, where no workspace is, and the hub switcher says "Stopped", with Start the hub in its menu, and the item in the menu bar has Start Hub. The strip and the pane say too that the hub is installed as a service. Start has launchd start the service, which launchd does for whoever asks, so it asks for no password, and the app connects once the hub listens. The app also connects by itself once the service is started another way, such as from a terminal or by the machine starting again, since it tries again as it does a paired hub it can't reach. Since the workspace stays, a service's hub that restarts, as for an update, and is stopped for a moment, doesn't take it off the screen. If launchd no longer has the service loaded, Start says so above the window, with the command that loads it again, which takes an administrator. If launchd hasn't answered in 30 seconds, as long as Start then waits for the hub to listen, Start says it couldn't start the hub, and leaves launchd to finish by itself, as the owner decided on 2026-11-28. Either brings the window back from the menu bar, where it would go unseen. The command line says the hub is stopped too, with the command that starts the service. *Not built:* Start on Linux, where the strip and the pane say the command that starts the service, the pane with Try again, and the switcher and the item have none. *Unconfirmed:* what the strip and the pane say of the service, and that the app tries again by itself.

  **A hub installed as a service, stopped.** *Unconfirmed.*

  ![This Mac's hub is stopped, installed as a service](screens/service-stopped.png)

**The app couldn't reach a hub, or start one.** *Unconfirmed.*

![No hub](screens/no-hub.png)
