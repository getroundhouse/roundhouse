# The build line

The build line, along the bottom of the sidebar, says which version of the app is running. It's also where the app says how updating is going, in place of the version. Its two buttons, for help and for Settings, are always at its right end.

- **The build line, at the bottom of the sidebar, says which version of the app is running.** It's faint, since it's mostly there for a bug report, which has to say which code it came from. It names the hub only when the hub is on another version, as the next rule says.
- **A hub on another version that the app leaves alone is named beside the app's version.** The build line then says both, such as `1.0.0 · hub 0.9.0`. That's a hub someone runs themselves, a hub installed as a service, or a hub newer than the app. Resting the pointer on the versions shows a card above them. The card says which version is the hub's and which the app's, and that the app leaves the hub for whoever started it to update.
- **The build line ends with two buttons, a question mark and then a gear.** The question mark opens a menu of Check for Updates and then Changelog. Changelog opens the history of `main` on GitHub, newest first, since every merge is published as the next version. *Not built:* a page of the changelog that starts at the version that's running (#1196). The gear opens Settings.

  **The question mark's menu, open over the sidebar.**

  ![The question mark's menu](../screens/help-menu.png)

- **Check for Updates looks for a newer version at once,** rather than waiting for the app's next look. It's in the question mark's menu, and in the app menu as Check for Updates…. The app also looks by itself, as it opens and every so often after. While a look you asked for is under way, the build line says it's checking. A newer version then shows on the update card, as `updates/update-card.md` says. Otherwise the build line says `Up to date` for a few seconds. A build that doesn't update itself says so instead.

  **The build line saying it's checking for updates.**

  ![Checking for updates](../screens/checking-for-updates.png)

- **What the build line says about updating takes the version's place, and moves nothing.** The line stays as tall whatever it says, so nothing in the sidebar moves as a look starts and ends. Words too long for the line are cut short before its buttons. A look you asked for is said over a problem that's showing, since you're waiting on it.
- **A problem updating shows in place of the version, until a later look works.** Resting the pointer on it shows a card with all of what it says and the detail of what went wrong. Most problems show at once. Not reaching the update server shows only once it has lasted a day, since being offline for a while is ordinary. It shows at once when you checked yourself. A feed or a download that isn't what the release workflow signed says `Update refused`, in red, since someone may be tampering with the update.

  **Not reaching the update server, in place of the version.**

  ![A problem updating](../screens/update-problem.png)

- **An app that can't replace itself where it is says so as it opens.** On a Mac, an app that runs from where it was downloaded asks to be moved to Applications. Checking for updates adds nothing to what it says, since no look can change it.
