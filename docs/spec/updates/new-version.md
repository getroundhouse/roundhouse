# A new version

Once the app has updated, its hub, each workspace and each chat move to the new version, and nothing at work stops for it.

- **Once the app is on a new version, it restarts its hub on that version at once, and no agent stops.** It does this even with agents at work, and while you're using the app. Each agent carries on where it was, on the version it started with. Waiting until nothing is running would mean never, since someone at work keeps starting agents. The hub waits only for a setup script that's running, or something it was asked to do, to finish first. A hub from a release whose agents stop when it restarts waits for them instead, as `updates/update-card.md` says.
- **A workspace stays on screen while the app connects to its hub again,** whether the app is restarting the hub or the hub went away. The main pane says `Connecting…` only when there's nothing else to show yet. What's typed meanwhile is kept, since that's often when someone starts their next prompt. Until the hub is back, Send is turned off and Enter does nothing, so what was typed stays in the composer to send then. Otherwise a hub that's being stopped could take the prompt, then cut its agent off. How the app connects again is `hubs.md`'s.
- **Each workspace moves to the new version by itself, once nothing in it is at work.** From then on, what it runs, its agents, terminals and scripts, runs on the new version. Until then, everything in it runs on the version before. A terminal that's open keeps it there too, since moving would end the terminal's shell.
- **A workspace's card says when the workspace is still on the version before.** Resting the pointer on the workspace's name, in its header, opens the card, as `workspaces.md` says. The card says which version the workspace is on, and that it moves to the hub's version once nothing in it is at work. The card is the only place that shows a workspace waiting to move.

  **The card of a workspace still on the version before.**

  ![The card of a workspace still on the version before the hub's](../screens/workspace-card-moving.png)

- **A chat says where its agent moved to a new version, with a rule across it.** The rule says `Roundhouse chat worker updated from 0.9.0 to 1.0.0`. It names Roundhouse, so it isn't taken for the agent's CLI or its model updating. It sits where the agent next started, above the prompt that started it, so everything under it ran on the new version. However many updates came in between, there's one rule, from the version the agent last ran on. An agent started again on the same version, such as after this Mac restarts, has no rule.

  **A prompt sent once the app had updated, under the rule saying its agent started on the new version.**

  ![A prompt sent once the app had updated, whose agent started on the new version](../screens/updated.png)
