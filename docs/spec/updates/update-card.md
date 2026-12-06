# The update card

While an update has something to say, a card sits over the build line, at the bottom of the sidebar. It says where the update has got to, and offers what to do next.

- **While an update has something to say, the update card shows over the build line.** It has the app's icon, says where the update has got to, and offers what to do next. The build line stays under it, so its buttons are where they always are. An update you asked for shows on the same card as one the app found by itself.
- **The card's info mark says which versions the update is between.** Resting the pointer on the mark, in the card's corner, shows a box just above the card and as wide as it. Its heading is the version the update is from, then the version it's to. Under that, it says what the update means for what's running.
- **Once an update is downloaded, the card says `Update ready`, and `Restart to update` installs it.** The card names the new version, with `What's new` beside it. `Restart to update` installs the update and opens the app again. Agents keep running, since quitting the app leaves the hub running. *Not built:* `What's new` opening a page of what the version changes (#500). Until then, it opens nothing.

  **The card once an update is downloaded.**

  ![Update ready](../screens/update-ready.png)

- **Restarting to update asks first when it would lose something that hasn't been sent.** The hub keeps what's typed and attached in a composer, a comment on the diff, and what's in the new-workspace dialog, so restarting loses none of those. First, restarting waits a moment for what's still on its way to the hub, as quitting does. If something would still be lost, the card asks in place of its button. It says how many chats and comments have something not sent, and offers `Keep working` and `Restart`. `Restart` asks again if more would be lost than it said.

  **The card asking first, since restarting would lose a comment that hasn't reached the hub.**

  ![Asking before restarting to update](../screens/restart-to-update-question.png)

- **Once the app has updated, the card says `Finishing update` until the hub is on the new version.** The app restarts its hub at once, as `updates/new-version.md` says, so the card usually shows only for a moment. While the hub waits for a setup script or a request under way, such as creating a workspace, the card says `Waiting on other work`.
- **A hub from before agents could outlive it waits for its agents to finish.** Restarting such a hub stops its agents, so the app restarts it only once nothing is running on it. Meanwhile the card says how many agents the update is waiting on, and how many terminals are open that restarting would end. Agents waiting on you, for an answer or an approval, are counted apart, since they never finish by themselves. An agent waiting on its pull request isn't counted, since the next hub keeps the wait. Another device that's only connected to the hub doesn't hold the update up.

  **The card while the update waits on an agent still running, with one more waiting on you.**

  ![Finishing the update](../screens/finishing-update.png)

- **`Restart now`, on the card while an update is finishing, restarts the hub without waiting for it.** When that would stop something, a dialog over the window asks first. It says what restarting stops, such as the agents still running on the version before, or a request it would cut off. Each of those agents picks up its conversation at its next prompt. `Not now` closes the dialog and changes nothing, so the update still finishes by itself. If more has started since the dialog asked, `Restart now` asks again. With nothing using the hub, `Restart now` restarts it at once without asking. If the update finishes by itself while the dialog asks, the dialog closes.
