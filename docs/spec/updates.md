# Updates

What someone sees when the app or its hub updates, how a hub is installed, or when there's no hub.

| File | Covers |
|---|---|
| `updates/installing-a-hub.md` | Installing and uninstalling a hub as a service |
| `updates/typing-roundhouse.md` | Typing `roundhouse` on a service's machine |
| `updates/updating-a-hub.md` | Updating a hub installed as a service |
| `updates/no-hub.md` | A stopped hub, or one the app couldn't reach or start |

- **Updating never stops running agents unless you choose to.** An update looks like this:
  1. The app downloads an update in the background and installs it when you quit, without relaunching. While the app keeps running in the menu bar, that's the item's Quit, as `menus.md` says, since closing the window and ⌘Q leave the app running. Everything shows as before, and running agents keep going on the old hub. *Unconfirmed:* `Restart to update` installs it sooner, and opens the app again.
  2. Once the app is on the new version, it restarts the hub at once, even with agents at work and while you're using the app. That stops nothing: each agent carries on where it was, on the version it started with, and the workspace stays on screen through it. Waiting until nothing is running would mean never, since someone at work keeps starting agents. It waits only for a setup script that's running to finish.
  3. Each workspace moves to the new version by itself, once nothing is at work in it. Until then, the card its name opens says which version it's on, and each of its chats says where its agent next starts on the new one, as "A chat on a new version" below shows.
  4. Only a real protocol break shows a screen, with how many agents are running and a way to restart the hub.

  Right after two breaks close together in how the hub talks to its workers, an update comes in steps. The app takes the last version before the second break. That version can still talk to the agents at work on the version before the first break, so it stops none of them. Once each workspace has moved to it, as step 3 says, the newest downloads, to install at the next quit or `Restart to update`. *Unconfirmed:* that the newest downloads as soon as the last workspace has moved, rather than at the next look.

  An app that's far behind also steps through the oldest release a newer one updates from, which can migrate its hub's database, on every platform. For example, an app on 0.1.250, where 0.1.320 updates from 0.1.300 and nothing older, takes the newest release before 0.1.320 first, and 0.1.320 at the next look after that. The hub's database is from the hub's own release, which can be older than the app's while the hub waits to restart. So the app steps from the older of the two. The app hears from this computer's hub a moment after it opens. Until then, it doesn't know the hub's release, so it takes no release that says the oldest release it updates from. That way an update that installs at a quit before then is never one the hub's database is too old for. A hub across a protocol break still says its release, so an app a break behind its hub takes the update it needs. The exception is a hub that has failed to start, before or after the app heard from it. Then the app goes only by its own release, so a release that fixes a broken hub still arrives. If the hub's database is older than that release's floor, the release's hub refuses it and leaves it untouched. *Unconfirmed.*
- **A hub from before agents could outlive it waits for them, and you can restart it yourself rather than wait.** Restarting one of those stops its agents, so the app restarts it only once nothing is running, as it did before. While the hub is older than the app and wasn't started by hand, the app offers to restart it. The offer says how many agents, setup scripts and terminals that would stop, since a terminal's shell runs beside the agents and stops with them. *Unconfirmed:* terminals. Each stopped agent picks up its conversation at its next prompt. *Unconfirmed:* `Restart now`, at the bottom of the sidebar, does it, as "The build line" below shows.
- **A workspace stays on screen while the app connects to a hub again,** whether the app is restarting the hub or the hub went away. What's typed meanwhile is kept, since that's often the moment someone starts their next prompt. Send and Enter wait until the hub is back, and what's typed stays in the composer, because a hub that's being stopped would take the prompt and then cut its agent off. The app only says "Connecting…" when there's nothing to show yet. *Unconfirmed:* that Enter waits, rather than sending once the hub is back.
- **An older hub keeps working.** The app hides or disables what it doesn't support, and only a real protocol break stops it.
- **The app manages one hub, and leaves every other to whoever runs it, wherever it runs.** The hub the app manages is this computer's while no service is installed for its data directory: the app starts it when it's needed, restarts it, updates it with itself and can stop it. Every other is a hub you manage: one installed as a service, one someone runs themselves, even on the same Mac, and any hub on another machine. The app connects to it and says when it's older, and only its admins stop it. A hub installed as a service updates itself when someone using a client says, as "A hub installed as a service" below says. The app never starts, restarts or stops a hub you manage, but for Start on a stopped service, as "When there's no hub" says. There's one data directory for each user, and one hub for each data directory. So `roundhouse hub install` hands the app's hub to you, with its workspaces and chats, since nothing moves. `hub uninstall` hands it back. A hub the app started that's running on that data directory would hold it, so the service's hub couldn't start. Install therefore stops the hub the app started once the service is defined, as `roundhouse hub stop` does, then starts the service. It says it's installed only once the service's hub is the one that answers. The owner decided these steps on 2026-11-28. A hub someone started by hand is theirs, so install refuses while one runs there, and says so. Not chosen: refusing while the app's hub runs.
- **A problem updating says so in the version's place at the bottom of the sidebar,** until a later check works. A card above it on hover shows all of what it says and the detail, since a long one is cut short before the buttons. A feed or package that isn't the one the release workflow signed says "Update refused" at once. Not reaching the update server only shows once it has lasted a day, since being offline for a while is ordinary, unless you check for updates yourself. An app that can't replace itself where it is says so when it opens, and one that macOS runs from where it was downloaded asks to be moved to Applications. *Unconfirmed.*

  **An app that macOS runs from where it was downloaded, asking to be moved to Applications. Its words are cut short before the buttons, and all of them show on hover.** *Unconfirmed.*

  ![Asking to be moved to Applications](screens/update-translocated.png)

  **An update refused, in red, since it isn't what the release workflow signed. Its words are cut short too.** *Unconfirmed.*

  ![An update refused](screens/update-refused.png)

- **Nothing about updating is a native dialog.** Checking for updates answers in the sidebar, and an update you asked for shows as the same card as one that downloaded by itself. Before restarting the app would lose what's typed, the update's card asks, in its own place. Before restarting now would stop agents, a dialog the app draws asks, over the window.
- **Check for Updates… in the app menu, and Check for Updates in the question mark's menu at the bottom of the sidebar, look right away,** rather than waiting for the next look. The next look comes when the app opens and every 10 minutes. Until the look finishes, the sidebar says it's checking, in the version's place. Beside it is a ring whose light goes round as a running task's does. That's said over a problem already showing, since whoever checked is waiting on it. A newer version shows as its card. What went wrong shows as a problem at once, even not reaching the update server, because you asked. Otherwise "Up to date" shows in the version's place for a few seconds, with a tick. A build that doesn't update itself says so the same way, and one that can't update where it is already says why. Whatever's in the version's place, the line stays as tall, so nothing in the sidebar moves as a check starts and ends. Words too long for it are cut short before the buttons, with all of them on hover. *Unconfirmed.*

  **The sidebar saying it's checking, in the version's place.** *Unconfirmed.*

  ![Checking for updates](screens/checking-for-updates.png)

  **What a check that found nothing newer says, for a few seconds.** *Unconfirmed.*

  ![Up to date](screens/up-to-date.png)

## The build line

The bottom of the sidebar shows which build is running, faint, since a bug report has to say which code it came from, and only brings up the hub when it isn't the app's build. While an update has something to say, a card with the app's icon sits over that line, saying where it's got to and what to do next, and the line stays, so its buttons are where they always are. An info mark in its corner says more on hover, in a box just above the card and as wide as it: which version it's updating from and to, as its heading, then what that means for what's running. Nothing about an update arriving or finishing by itself is a modal or a notification, since every merge publishes one. The one dialog is the one you ask for, before `Restart now` stops something. *Unconfirmed:* all of this section, and each screen in it.

- **The build line ends with two buttons, a question mark and then a gear,** faint until the pointer is on one. The question mark's menu has Check for Updates, then Changelog, and is where help goes as there's more of it. It opens upward, with its right edge at the button's, so it stays over the sidebar. Changelog opens the history of `main` on GitHub, newest first, since every merge is published as the next version. *Not built:* a page of the changelog, and one that starts at the version that's running. The gear opens Settings, as `Cmd-,` does, which its tooltip says. *Unconfirmed.*

  **The question mark's menu, open over the sidebar.** *Unconfirmed.*

  ![The question mark's menu](screens/help-menu.png)

- **An update is downloaded.** The card says "Update ready" with the version, and `What's new` beside it, a link to a page of what the version changes. It's only on this card, since that's when someone is deciding to take the update. *Not built:* the page, so the link opens nothing. `Restart to update` is the card's main action. That installs it and opens the app again, and agents keep running, since the hub outlives the app. Quitting installs it too. What's typed and attached in a composer isn't lost, since the hub keeps it, as `chats.md` says. Nor is an answer being typed to a question, or a comment being written, as `diff.md` says. Nor is what's in the new-workspace dialog, as `workspaces.md` says. So restarting first waits up to two seconds for what's still on its way there, such as a file just attached, as quitting does. Anything else not sent would be lost, such as what the hub didn't take in time, like a prompt still on its way. When there's something, the card asks first. Its title becomes "Restart to update?", it says how many chats and comments have something it would lose, and `Keep working` and `Restart` take its button's place. The question holds nothing else up, so more can be typed while it asks. `Restart` asks again if more would be lost than it said.

  **The card once an update is downloaded, with What's new and Restart to update.** *Unconfirmed.*

  ![Update ready](screens/update-ready.png)

  **The card asking first, when restarting would lose a comment that hasn't been sent.** *Unconfirmed.*

  ![Asking before restarting to update](screens/restart-to-update-question.png)

- **The app has updated, and a hub from before agents could outlive it is still running them.** Any other local hub has restarted by then, so the update is done. No card shows, unless it's waiting for a setup script to finish. Then the card says "Finishing update" and "Waiting on other work", and the app goes on using that hub until it has gone. *Unconfirmed.* For one of these, the card says "Finishing update" and how many agents it's waiting on. It also says how many terminals are open that restarting the hub would end, such as "1 terminal is open". A terminal never ends by itself, so this makes it clear what to close. The card says "Waiting on other work" when what's left is a setup script, or a request still under way, such as creating or archiving a workspace. The app restarts the hub as soon as that's done. Another client that's only connected doesn't hold it up, since it loses nothing. Waiting on it would keep the update waiting for as long as it stays open. The app on another device connects again to the next hub, and the command line, following a chat with `attach`, stops and says where to pick it up again. An agent waiting on its pull request doesn't hold the update up, and isn't counted, since the new hub goes on with the wait. It starts the agent again once the wait ends. *Unconfirmed.* An agent that asked you something, or wants an approval, holds the update up too, and never finishes by itself. So the card says that apart, as "1 agent is waiting on you", or after the rest, as "Waiting on 1 agent. 1 more is waiting on you." Otherwise the update looks stuck, since nothing in the sidebar shows as working.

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

- **A chat says where its agent moved to a new version,** with a rule across it, drawn as a compaction's is. The rule has an arrow rising out of a circle, and says `Roundhouse chat worker updated from 0.9.0 to 1.0.0`. It names Roundhouse, so it isn't taken for the agent's CLI or its model updating, and says both versions on one line. A new version brings the worker's new tools and fixes, so that's where they reach the agent, and a bug report has to say which version a turn ran on. What the agent was told when the chat began stays as it was, since its CLI keeps that with the conversation. The rule is where the agent next starts, above the prompt that started it. That prompt is drawn where the agent read it. So everything under the rule ran on the new version, and a chat nobody goes back to says nothing. However many updates came before then, there's one rule, from the version the agent last ran on. An agent started again on the same version, as after the Mac restarts, has none. An update leaves the API's cache of the conversation as it was, so the rule says nothing of it. A prompt that found it expired after all says so with its own rule, as `chats.md` says, since then it's the wait that cost it. *Unconfirmed:* the rule's mark, where it goes, and that it says nothing of the cache.

  **A prompt sent once the app had updated, under the rule saying its agent started on the new version.** *Unconfirmed.*

  ![A prompt sent once the app had updated, whose agent started on the new version](screens/updated.png)

- **A workspace still on the version before the app's,** whose name's card says which version it's on, and that it moves to the app's once nothing in it is at work, as `workspaces.md` says of the card. It's the only place that shows a workspace waiting to move. *Unconfirmed.*

  **The card of a workspace still on the version before the app's.** *Unconfirmed.*

  ![The card of a workspace still on the version before the app's](screens/workspace-card-moving.png)
