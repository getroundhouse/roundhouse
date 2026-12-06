# The update card

The update card, over the build line at the bottom of the sidebar, says where an update has got to, and offers what to do next.

- **The update card shows over the build line while an update is ready, finishing, or asking something.** It has the app's icon. The build line stays under it, so its buttons are where they always are. An update you asked for shows on the same card as one the app found by itself.
- **The info icon in the card's corner says which versions the update is between.** Resting the pointer on it shows a box just above the card and as wide as it. Its heading is the version the update is from, then the version it's to. Under that, it says what the update does to what's running, or what it's waiting on.
- **Once an update is downloaded, the card says `Update ready`, and `Restart to update` installs it.** The card names the new version, with `What's new` beside it. `What's new` is only on this card, since that's when someone is deciding to take the update. `Restart to update` installs the update and opens the app again. Agents keep running, since quitting the app leaves the hub running. *Not built:* `What's new` opening a page of what the version changes (#500). Until then, it opens nothing.

  **The card once an update is downloaded.**

  ![Update ready](../screens/update-ready.png)

- **Restarting to update asks first when it would lose something that hasn't reached the hub.** The hub keeps what's typed and attached in a composer, an answer being typed to a question, a comment being written on the diff, and what's in the new-workspace dialog. Each reaches the hub as it's written, so restarting loses only what hasn't yet. First, restarting waits a moment for what's on its way, as quitting does. If something would still be lost, the card asks in place of its button. It says how many chats and comments have something the hub doesn't, and offers `Keep working` and `Restart`. `Restart` asks again if more would be lost than it said.

  **The card asking first, since restarting would lose a comment that hasn't reached the hub.**

  ![Asking before restarting to update](../screens/restart-to-update-question.png)

- **Once the app has updated, the card says `Finishing update` only while its hub waits to restart.** The hub usually restarts on the new version before the app has connected to it, so no card shows. It waits for a setup script that's running, or for something it was asked to do, such as creating a workspace. Meanwhile the card says `Waiting on other work`, and everything goes on working on the version before.
- **A hub from a release whose agents stop when it restarts waits for them to finish.** So the app restarts it only once nothing is running on it. Meanwhile the card says how many agents the update is waiting on, and how many terminals are open that restarting would end. Agents waiting on you, for an answer or an approval, are counted apart, since they never finish by themselves. An agent waiting on its pull request isn't counted, since the restarted hub goes on waiting for it. Another device that's only connected to the hub doesn't hold the update up.

  **The card while the update waits on an agent still running, with one more waiting on you.**

  ![Finishing the update](../screens/finishing-update.png)

- **`Restart now`, on the card while an update is finishing, restarts the hub at once.** When that would stop something, a dialog over the window asks first. It says what restarting stops, such as the agents still running on the version before, or something the hub was asked to do. Each of those agents picks up its conversation at its next prompt. `Not now` closes the dialog and changes nothing, so the update still finishes by itself. If more has started since the dialog asked, `Restart now` asks again. With nothing using the hub, `Restart now` restarts it at once without asking. If the update finishes by itself while the dialog asks, the dialog closes.
