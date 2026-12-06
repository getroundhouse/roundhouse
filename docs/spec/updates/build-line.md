# The build line

The build line, along the bottom of the sidebar, says which version of the app is running. It's also where the app says how updating is going, in place of the version. Its two buttons, for help and for Settings, are always at its right end.

- **The build line, at the bottom of the sidebar, says which version of the app is running.** It's mostly there for a bug report, which has to say which version it came from. It names the hub too when the hub is on another version that the app leaves alone, as the next rule says.
- **A hub on another version that the app leaves alone is named beside the app's version.** The build line then says both, such as `1.0.0 · hub 0.9.0`. The app leaves alone a hub installed as a service, one someone runs themselves, one on another machine, and one newer than the app. Resting the pointer on the versions shows a card above them. The card says which version is the hub's and which the app's, and that the app leaves the hub for whoever started it to update.
- **The build line ends with two buttons, a question mark and then a gear.** The question mark opens a menu of Check for Updates and then Changelog. Changelog opens the list of changes merged into Roundhouse, on GitHub, newest first, since each is published as the next version. *Not built:* a page of the changelog that starts at the version that's running (#1196). The gear opens Settings.

  **The question mark's menu, open over the sidebar.**

  ![The question mark's menu](../screens/help-menu.png)

- **Check for Updates checks for a newer version at once,** rather than waiting for the app's next check. It's in the question mark's menu, and in the menus as Check for Updates…, where `menus.md` says. The app also checks by itself, as it opens and every so often after. While a check you asked for is under way, the build line says `Checking for updates…`. A newer version then shows on the update card, as `updates/update-card.md` says. Otherwise the build line says `Up to date` for a few seconds. A copy that wasn't installed from a release, such as one built from its source, says `This build doesn't update itself` instead.

  **The build line saying it's checking for updates.**

  ![Checking for updates](../screens/checking-for-updates.png)

- **What the build line says about updating takes the version's place, and nothing else in the sidebar moves.** The line stays as tall whatever it says. Words too long for the line are cut short before its buttons. While a check you asked for is under way, the line says it's checking, even over a problem it was showing.
- **A problem updating shows in place of the version, until a later check works.** Resting the pointer on it shows a card with all of its words, which the line may have cut short, and what went wrong. Most problems show at once. Not reaching the update server shows only once it has lasted a day, since being offline for a while is ordinary. It shows at once when you checked yourself. An update feed or a download that Roundhouse didn't sign says `Update refused`, in red, since someone may be tampering with the update.

  **Not reaching the update server, in place of the version.**

  ![A problem updating](../screens/update-problem.png)

- **An app that can't replace itself where it's installed says so as it opens.** It says `Can't update Roundhouse where it is`, and its card says what it can't change. Checking for updates adds nothing to that, since checking again can't change where the app is.

  | Platform | When the app can't replace itself |
  |---|---|
  | Mac | This user can't change the app or the folder it's in. An app macOS runs from where it was downloaded says `Move Roundhouse to Applications to update it` instead |
  | Linux | This user can't change the folder the AppImage is in. The AppImage itself can be read-only |
  | Windows | Never, since the app is installed in this user's folder |
