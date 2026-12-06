# The hub switcher

The window shows one hub's workspaces at a time: this Mac's hub, or a hub on another machine that this Mac has paired with. The hub switcher, at the top of the sidebar, chooses which.

- **The hub switcher, above Home, names the hub the window shows, and its menu chooses another.** The menu lists This Mac and every hub this Mac has paired with, and ticks the one showing. Choosing a hub shows its workspaces in the sidebar, and only its. Below a line, the menu has Pair a device with this Mac… and Connect another hub….

  **The hub switcher's menu, with a hub on another Mac listed below this Mac's.**

  ![The hub switcher's menu](../screens/hub-switcher-menu.png)

- **The switcher says why the hub showing isn't ready, and how many workspaces on other hubs need a look.** A word after the hub's name says why, such as Connecting…, Offline or Stopped. A workspace needs a look when it has a reply you haven't read, or is waiting on you. In the menu, a hub that isn't showing has its count at its row's end, and a hub that isn't ready says why there. A hub on another machine that the window hasn't shown since the app started has neither. While this Mac's hub is stopped, the menu has Start the hub under This Mac, as `menus.md` says.
- **A hub that isn't showing never takes the keyboard, or opens a dialog over the hub that is.** A dialog it opens, such as one asking to restart it to finish an update, waits until you choose that hub again. Choosing one hub and then another quickly ends on the one chosen last, even when the first takes longer to reach.
- **Each hub keeps where it was while another shows.** Choosing it again shows the workspace it showed, with what was typed there still in place. Pairing again with a hub keeps all of that too.
- **Connect another hub adds a hub on another machine, from the pairing link that Pair a device made there.** Connect is greyed out until a pairing link is pasted. Text that isn't one gets a reason under it, such as a link from a newer version of the app. Once a link is pasted, the dialog shows the hub's name, the start of its key, and the name this Mac will pair as. The dialog also shows the host of the hub's relay, if it has one.

  **Connect another hub, showing the hub the link is for before connecting.**

  ![Connecting another hub](../screens/connect-hub.png)

- **When connecting fails, the dialog says why, and stays open.** When the hub couldn't be reached, the link stays, to try again. When the link was used or expired, it's selected, so pasting a new one replaces it.
- **Once paired, the hub is saved, and the window shows it.** The menu lists it from then on. The app opens on it when it was the hub showing as the app quit. A hub is told apart by its key rather than its name, so a hub set up again with a new key is saved as another hub.
- **A hub that can't be reached stays showing,** with the workspace that was open, as `updates.md` says. The switcher says Offline while the app keeps trying. When the hub no longer lets this Mac in, such as after someone revoked this Mac's access there, the window offers Pair again… and Switch to This Mac. It never shows this Mac's workspaces in its place until you choose.
- **Pair a device with this Mac makes a link that another device pairs with, to reach this Mac's hub.** The dialog shows the link as a QR code and as text, with when it stops working. A phone scans the code, and another computer pastes the link into Connect another hub…. Copy link copies the link, and then says Copied. As soon as a device pairs, the dialog names it, with a Done button. The item is in the menu whichever hub shows, and greyed out only while the app isn't connected to this Mac's hub.

  **Pairing a device with this Mac, waiting for it to pair.**

  ![Pairing a device, waiting](../screens/pair-device.png)

- **A pairing link works once, for ten minutes.** Making another leaves the earlier ones working until then. Once a link has expired, it can't be copied, and the dialog offers Create new link, as it does when a link couldn't be made.
