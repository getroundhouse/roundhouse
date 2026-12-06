# Sidebar

- **The hub switcher sits above Home, Create and Search, in the same top block.** Its single-line outlined selector names the selected machine in muted text and opens its menu with a double chevron. It shows connection status inline when degraded, or a bright count when workspaces on background hubs need a look. The menu lists this device and saved hubs, each with its host or status, and any count needing a look at its row's end. It checks the selected one, after its host. After a line, it offers **Pair a device with this Mac…** and **Connect another hub…**. Selecting a hub shows only its workspaces; each hub keeps its own open panes and drafts while the window stays open. *Unconfirmed:* the single-line selector, inline status and background attention count.

  **The hub switcher's menu, with a saved hub listed beside this Mac.** *Unconfirmed.*

  ![The hub switcher's menu](screens/hub-switcher-menu.png)

- **Background hubs cannot take focus or open dialogs over the selected hub.** Their pending dialogs wait until they are selected again. An earlier connection request cannot override a later hub choice. Pairing again with the same hub key renews its saved connection and preserves its open view and pending drafts. A link from a hub with another key is saved as a separate hub. Quitting counts what it would lose on every hub the window has opened, not only the selected one. *Unconfirmed.*
- **Add project opens one dialog on every hub, this Mac's and a remote one.** Its search has focus as it opens, the list of the repositories the hub's connected GitHub accounts can see is under it, and a field for an address on another host is under that. Each repository's row has GitHub's mark, its owner and name, Private for a private one, and the accounts that can see it, by what GitHub calls them. On this Mac's hub, **Choose a Folder…** at the dialog's foot closes it and opens the folder picker, which adds a checkout on this Mac. On a remote hub the foot has only Cancel and Add, and a remote hub with no projects offers Add project, as this Mac's does. *Unconfirmed:* what a remote hub with no projects says, and that it offers only Add project, without Switch to This Mac.

  **Add project on this Mac's hub, with the repositories two GitHub accounts can see, and one picked.** *Unconfirmed.*

  ![Add project on this Mac's hub](screens/add-project.png)

  **Add project on a remote hub, with no folder to choose.** *Unconfirmed.*

  ![Add project on a remote hub](screens/add-project-remote.png)

- **Typing in the search asks the hub once typing has paused for a quarter of a second, not at every key,** and the list keeps what it showed until the answer comes. It finds what has the search in its owner or name, whatever the case. A long list is read a page at a time, the next once the list is scrolled to its end, with a last row saying Reading more… meanwhile. *Unconfirmed:* the pause, and the last row.
- **Add, or Return, adds the repository picked, by GitHub's ID for it, or the address typed, by its address.** Typing an address unpicks the repository, and picking one empties the address, so what's added is plain. Once the hub has the project, the dialog closes. Adding a repository that's already a project adds nothing more, and the dialog closes as it would on adding it, with nothing more shown of the project. What goes wrong is said in a red banner under the address, and the dialog stays open, such as a repository no account can see any more, or an address that holds a credential. *Unconfirmed:* that the dialog only closes, showing nothing of the project, and the banner.

  **Add project once the hub refused the repository picked, which no connected account can see any more.** *Unconfirmed.*

  ![Add project when adding failed](screens/add-project-failed.png)

- **Down and Up in the search move the pick through the list a row at a time, as clicking a row picks it, so the address empties,** and the list scrolls to keep the picked row in sight. Down with nothing picked picks the first row, and Up with nothing picked does nothing. The pick stays on the first or last row rather than going past it, and moving it to the last row reads the next page, as scrolling to it does. Typing in the search still types, so a search can be typed, picked from and added without the pointer. *Unconfirmed.*
- **While the list is first read, it says it's reading the repositories the GitHub accounts can see.** *Unconfirmed.*

  ![Add project while the list is read](screens/add-project-reading.png)

- **With no GitHub account connected, the list says so, under the mark, with Open Settings, which closes the dialog and opens Git in Settings, where one is connected.** An address can still be typed. *Unconfirmed.*

  ![Add project with no GitHub account](screens/add-project-no-account.png)

- **With nothing the accounts can see matching the search, the list says so, naming the search.** *Unconfirmed.*

  ![Add project with nothing matching the search](screens/add-project-no-match.png)

- **When GitHub couldn't be read, the list says Couldn't read GitHub, under the mark in red, with the hub's reason and Try Again,** which reads it again. *Unconfirmed.*

  ![Add project when GitHub couldn't be read](screens/add-project-unread.png)

- **Connect another hub previews a valid pairing link from that machine before connecting, and stays open on failure.** `Connect` is off until a valid `roundhouse://pair?…` link is pasted, when the dialog previews the hub's name, its candidate addresses and the computer name this device pairs as. Errors show inline in red, keeping the link when the hub was unreachable and selecting it for replacement when the code was used or expired. The app saves the connection after pairing and returns to the selected hub when reopened. An unreachable hub remains selected, keeps any open workspace pane on screen, shows its status and retries; a revoked or changed key offers **Pair again…** and **Switch to This Mac**, and never silently shows this device's workspaces instead. *Unconfirmed.*

  **Connect another hub, previewing the parsed machine and addresses before connecting.** *Unconfirmed.*

  ![Connecting another hub](screens/connect-hub.png)

- **Pair a device with this Mac is always in the hub switcher, talking to this device's hub whichever hub is selected.** It is disabled only while this device's hub is disconnected. Its dialog asks the local hub for a single-use link, shows a QR code beside the copyable link and when it expires, and offers **Cancel** and **Copy link**, which says **Copied** once pressed. While open it waits on a dedicated connection to the local hub for a device to claim the link, replacing the spent link with confirmation of the paired device's name and **Done** as soon as the device connects. An expired link cannot be copied; expiry or a failed request offers **Create new link**. Each link lasts ten minutes or until used, and making another leaves earlier links valid until then. Pairing links are not saved in settings. *Unconfirmed.*

  **Pairing a device with this Mac, waiting for it to connect.** *Unconfirmed.*

  ![Pairing a device, waiting](screens/pair-device.png)

  **Pairing a device with this Mac, once the other computer has connected.** *Unconfirmed.*

  ![Pairing a device, connected](screens/pair-device-paired.png)

- **Home, Create and Search sit at the top, above the workspaces, with a line under them.** Home shows every workspace in place of the workspace, as `home.md` says, and Create opens the new-workspace dialog for the selected workspace's project, or for the one Home's list shows while Home shows, as `Cmd-N` does. Each is a muted icon and label on a list's row, washed as a chosen row is while what it opens is showing, as `components.md` says. *Unconfirmed.*

  **The sidebar while Home shows, with Home filled, and a pencil on the workspace Home hides, which has something typed in it.** *Unconfirmed.*

  ![The sidebar while Home shows](screens/sidebar-on-home.png)

- **Search is only a place for searching.** *Not built:* it does nothing when pressed, and what it searches isn't decided.
- **The workspaces are listed by project, under a small faint heading.** A project's row has its folder, its name in medium weight, and a button for a new workspace in it. Its workspaces are set in below it, so they read as its, each with its mark and its name at body size. A project's row and a workspace's are regular rows, 36px, as Home, Create and Search are, and the heading over them is a small one, as `look.md` says. A project's row and its workspaces are 4px apart, so they read as one list, and 8px before the next project, so each project reads as apart from the next. *Unconfirmed.*
- **Add project is at the heading's right end, in words,** so it isn't taken for the button for a new workspace on each project's row under it. The heading shows before there's a project too, so the button is in the same place from the start. Without a hub, such as while it restarts, Add project is greyed out, and the heading shows only over projects already listed. *Unconfirmed:* without a hub.
- **An archived workspace isn't listed.** Home shows archived workspaces, and brings one back, as `home.md` says.

## Back and forward

- **`Cmd-[` and `Cmd-]` go back and forward through the workspaces the window has shown, as a browser's Back and Forward do.** They're there because what's wanted is most often the workspace you just left, such as after turning to one an agent finished in. Every way of choosing a workspace counts: its row, Home, a notification, making it, or the keys. Choosing one after going back forgets those Back came back from, as a browser forgets them once a link is followed. They stop at either end, rather than going round, and pass over a workspace archived since. The window keeps where it's been until the app quits, as it keeps which sidebars show. From Home, Back comes back to the workspace Home covers, as a browser's Back comes back from the page it's on. Forward goes on from that workspace, putting Home away. Back and Forward in the View menu do the same, greyed out where there's nowhere to go. *Unconfirmed:* from Home, the View menu's items, and each hub's window keeping where it's been.
- **`Cmd-Option-Up` and `Cmd-Option-Down` go to the workspace above and below in the order shown,** round from the last to the first and the first to the last, for going through them one by one. Each is a choice that Back comes back from.

## Hiding and widening

- **A button in the window's top left corner, beside the window's buttons on a Mac, hides the sidebar, and shows it again,** as the button at the other end of the header does the sidebar of changes. It stays where it is whether the sidebar shows or not, so it's always in the same place. The exception is full screen, where macOS puts the window's buttons away and it sits where they were. Off the Mac, the button that opens the menus is in the corner too, as `menus.md` says. While the sidebar is hidden, the workspace has its room, and what's in the strip along the top starts after the corner's buttons. That's the workspace's header, Home's bar, or an error. An error sits above the header and leaves it to start at the window's edge. The choice holds until the app quits. `Cmd-B` hides and shows it too, as `Cmd-Shift-B` does the sidebar of changes, and the button's tooltip says so. *Unconfirmed:* the tooltip.

  **The sidebar hidden, with the workspace's header starting after the button that shows it again.** *Unconfirmed.*

  ![The sidebar hidden](screens/sidebar-hidden.png)

- **Both sidebars slide open and shut, in a fifth of a second,** each moving out past its edge of the window as one piece, so it's plain where it went. What's beside a sidebar moves with it, so nothing jumps. A sidebar turned back partway slides from where it had got to. Reduce Motion skips the slide.
- **Dragging a sidebar's inner edge changes how wide it is,** from 220px to 480px for this one and from 300px to 800px for the sidebar of changes, and no wider than leaves 360px between the two. This one can push the sidebar of changes as far as its narrowest, and the sidebar of changes drags only into the room this one leaves. The pointer shows the edge can be dragged, and the edge shows a short bar while the pointer is on it. The width holds in every workspace, and while the sidebar is hidden, until the app quits.

  **The pointer on the sidebar's inner edge, which shows its short bar.** *Unconfirmed.*

  ![The sidebar's edge under the pointer](screens/sidebar-edge.png)

- **In a window too narrow for both sidebars at their widths and 360px between them, the sidebar of changes gives way first, and then this one.** Each gives way no further than its narrowest, and is as wide as it was dragged again once the window has the room. A window narrower still squeezes what's between them. A sidebar takes as much of the window as shows of it. So one sliding away gives up its room as it goes and the other widens into it, rather than all at once. The sidebar of changes takes room only where it shows, so on Home and in Settings this one is as wide as it was dragged.
- **A sidebar dragged to within 8px of its usual width takes it,** which is 290px for this one and 432px for the sidebar of changes, so the usual layout is easy to get back to.
- **A Mac's trackpad taps as the edge takes its usual width,** as Keynote's does when what's dragged lines up with a guide, so the place can be felt without looking. It taps once as the edge arrives, and not again while the pointer moves on within reach of it, or as the edge leaves. A mouse feels nothing, and macOS decides from the trackpad, accessibility settings and the person's preferences whether it plays. *Unconfirmed.*

## Parts

| File | Covers |
|---|---|
| `sidebar/rows.md` | What a workspace's row says of it: its mark, its lines, and what's waiting at its end |
| `sidebar/order.md` | The order of workspaces and projects, and dragging a project to move it |
| `sidebar/collapsed-projects.md` | Putting a project's workspaces away under its row |
| `sidebar/unread.md` | Seeing which chats have a reply you haven't read or are waiting on you, and marking them read |
| `sidebar/archiving.md` | Archiving a workspace from the sidebar, and where the window goes after |
