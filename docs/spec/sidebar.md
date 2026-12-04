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
- **The sidebar shows every workspace's pull request,** as the hub sends it, which the app tells it the sidebar shows. *Unconfirmed.*
- **Add project is at the heading's right end, in words,** so it isn't taken for the button for a new workspace on each project's row under it. The heading shows before there's a project too, so the button is in the same place from the start. Without a hub, such as while it restarts, Add project is greyed out, and the heading shows only over projects already listed. *Unconfirmed:* without a hub.
- **An archived workspace isn't listed.** Home shows archived workspaces, and brings one back, as `home.md` says.
- **A workspace's mark speaks for its open chat with the most going on:** one whose agent is working, then one that stopped short, then one that only left something running. A chat whose turn failed is stopped short whatever it left running, since it needs you more. *Unconfirmed.*
- **A workspace's row shows how many lines it has added and removed,** in green and red at its right, with either left out when it's none. They come first at the row's end, before the pencil and the clock, and slide aside with them for the button that archives it. Nothing shows while they're not known, for a workspace with no changes, or while the row says what the workspace is waiting on the hub for.
- **A workspace's lines change within a moment of a file changing in it, while any client shows the workspace and its worker runs.** It doesn't matter who changes the file, so an edit in an editor shows as the agent's do. A build writing into a folder git ignores changes nothing. At other times, the lines are as the hub last read them. The hub reads them as a turn ends in the workspace and as its branches move, such as with a commit or a checkout. A worker runs once something has started it, such as a prompt. So after the hub starts again, a shown workspace whose worker had stopped has its lines as last read until then.
- **A workspace's row shows a pencil while something typed in it isn't sent,** in a chat's composer, attached there, or as an answer to a question, so a prompt left half-written in another workspace isn't forgotten. The workspace showing has none, since what's typed in it is in view, but has one while Home shows in its place. It's muted, at the row's right end, in the place of the button that archives the workspace under the pointer, so no more of the name is cut short than the pencil needs. When the button shows, the pencil slides aside to just left of it, a little further from it than the icons' own edges would put it, so the two don't run together, and it slides back as the button goes. *Unconfirmed.* What's typed and attached in a composer is the hub's, as `chats.md` says, so a row has a pencil for it from before the app opened, and in another client. *Not built:* an answer being typed is only in the app that has it, so no other client shows a pencil for it.

  **Something typed in two workspaces that aren't showing, with the pointer on one of them.** *Unconfirmed.*

  ![Something typed in two workspaces](screens/drafts.png)

## Back and forward

- **`Cmd-[` and `Cmd-]` go back and forward through the workspaces the window has shown, as a browser's Back and Forward do.** They're there because what's wanted is most often the workspace you just left, such as after turning to one an agent finished in. Every way of choosing a workspace counts: its row, Home, a notification, making it, or the keys. Choosing one after going back forgets those Back came back from, as a browser forgets them once a link is followed. They stop at either end, rather than going round, and pass over a workspace archived since. The window keeps where it's been until the app quits, as it keeps which sidebars show. From Home, Back comes back to the workspace Home covers, as a browser's Back comes back from the page it's on. Forward goes on from that workspace, putting Home away. Back and Forward in the View menu do the same, greyed out where there's nowhere to go. *Unconfirmed:* from Home, the View menu's items, and each hub's window keeping where it's been.
- **`Cmd-Option-Up` and `Cmd-Option-Down` go to the workspace above and below in the order shown,** round from the last to the first and the first to the last, for going through them one by one. Each is a choice that Back comes back from.

## Order

- **Each project's workspaces are listed last active first,** unless oldest first is chosen instead. *Unconfirmed:* oldest first.
- **The order is chosen from a button at the heading, before Add project.** The button shows only while the pointer is on the heading, as a row's archive button does, or the keyboard's focus is on it. That keeps the list quiet. Its menu ticks the order chosen, which lasts once the app quits. The projects keep their order, and `Cmd-Option-Up` and `Cmd-Option-Down` go in the order shown. *Unconfirmed.*

  **The menu of orders, opened from the button at the heading, with the one chosen ticked.** *Unconfirmed.*

  ![The menu that chooses the order](screens/sort-menu.png)

- **Last active puts first the workspace someone most recently did something in,** by the hub's clock, so every client agrees. Nothing its agents do counts, not even finishing a turn, so the workspaces at work stay where they are until someone turns to one.
- **What counts is making the workspace, making a chat in it, sending one of its agents a prompt, and answering one of its agents' questions or approvals.** A prompt counts as it's sent, or as it's queued for when the agent finishes, rather than when the queue sends it, so a workspace doesn't jump up long after anyone touched it. A new workspace starts at the top, and the note that one is on its way is where it will go. *Unconfirmed.*
- **While someone is using the list, the order holds still,** so a row doesn't move out from under a click. It holds while the pointer moves over the list and for a second and a half after it stops. It also holds while a row's menu is open, which would go if its row moved. Pressing a key ends it until the pointer moves again, so the order goes on changing while someone types with the pointer resting there. A workspace that comes meanwhile goes after the others until it ends. So does the note that one is on its way, if it comes meanwhile too. Then each row slides to its place. A note already showing as the order began to hold keeps its place, and the workspace takes it once it's made, so nothing moves. If the workspace can't be made, the rows under the note close up. Choosing another order from the heading takes at once. *Unconfirmed.*
- **When the order changes, or a row comes or goes, each row that moves slides from where it was to its new place,** in a fifth of a second, as the sidebars do, so it's plain where it went. One turned back partway slides from where it had got to, and Reduce Motion skips the slide. *Unconfirmed.*

## Collapsing a project

- **Pressing a project's row collapses it, which puts its workspaces away under the row, and pressing it again brings them back,** so a project nobody is working in takes one line. Its button for a new workspace stays, and pressing that doesn't collapse it. A workspace that's showing goes on showing while its project is collapsed. *Unconfirmed.*
- **A project with no workspaces has nothing to collapse,** so its row has no chevron, and a press does nothing. *Unconfirmed.*
- **While the pointer is on a project's row, a chevron shows after its name,** pointing down at the workspaces a press would put away, so it's plain the row can be pressed without a chevron on every project. A collapsed project keeps the chevron, pointing right, wherever the pointer is, so it isn't taken for a project with no workspaces. The project's folder stays where it is throughout, since it's the project's own icon. *Unconfirmed.*
- **A collapsed project's name is at full brightness while one of its workspaces needs a look.** It says how many do, before its button for a new workspace. It stands out as a workspace's name does for its chats, so a reply or a question in a project that's collapsed isn't missed. It has no mark, since what its agents are doing isn't about you. *Unconfirmed.*

  **The first project collapsed, with a reply nobody has read in one of its workspaces, and the pointer on the second project's row.** *Unconfirmed.*

  ![A collapsed project](screens/project-collapsed.png)

- **The workspaces stay where they are while whatever comes after the project slides up over them, in a fifth of a second, and down off them as they come back,** as the sidebars slide, so it's plain where they went. The last project's are covered the same way, from the bottom, with nothing after it to see. The chevron turns as far as they've gone. A fold turned back partway goes on from where it had got to, and Reduce Motion skips it. *Unconfirmed.*
- **Which projects are collapsed lasts once the app quits,** on this Mac, as the order does. *Unconfirmed.*
- **`Cmd-Option-Up` and `Cmd-Option-Down` pass over a collapsed project's workspaces,** since they go in the order shown. From a workspace that's showing in a collapsed project, they go to the nearest one showing below or above where its row would be. *Unconfirmed.*
- **Opening a workspace in a collapsed project brings the project's workspaces back,** so the workspace showing has its row: from Home, from a notification, by restoring it, or by making a new one in the project. *Unconfirmed.*

## The projects' order

- **Dragging a project's row moves the project, with its workspaces, among the others.** Its row and its workspaces follow the pointer up and down the list as one, on a raised surface over the others, and go no further than either end of the projects. It changes places with the project beside it once it covers half of it, whichever way it's going. That project slides into the place it left. Held within 24pt of the list's top or bottom, or past it, it scrolls the list on as far as the list's end, so a project can be taken past what's in sight. The further it's held toward the edge and past it, the faster the list scrolls. How fast is worked out as it is for a chat's text being selected past its edge, but from 24pt inside the list rather than from its edge. Let go, it slides the rest of the way into its place. *Unconfirmed.*

  **The first project held partway down over the second, on its raised surface. It covers less than half of the second, so its own place is still empty.** *Unconfirmed.*

  ![A project being dragged](screens/project-dragged.png)

- **The pointer is an open hand over a project's row, and a closed one while it's dragged,** as `look.md` says for what can be dragged. A press that doesn't move still collapses the project. *Unconfirmed.*
- **The order lasts once the app quits,** on this Mac, as which projects are collapsed does. Until a project is dragged, the projects are in the hub's order, and one added later goes after those that have been placed. `Cmd-Option-Up` and `Cmd-Option-Down` go in the order shown. *Unconfirmed.*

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

## Replies you haven't read

- **A chat that needs a look has its name at full brightness in medium weight,** in its tab and in its workspace's row. A chat needs a look when it has a reply you haven't read, or when it's waiting on you for an answer or an approval. Every other name is muted, so which agents have finished or are stuck since you last looked stands out without opening each one. That includes the selected workspace's name and the open chat's title, which look as they do when they aren't selected, as `look.md` says for lists. A chat waiting on you stays that way until it's answered, whether or not it's showing. Its mark doesn't change, since what's about you is on the name, not the mark, as `look.md` says. A reply is the end of a turn, and one the agent was cut off from shows as stopped short instead. The hub keeps how far each chat is read, so every client agrees. *Unconfirmed.*

  **Replies you haven't read, in another workspace and in this one's other chat, which the sidebar shows by each workspace and the tabs by each chat.** *Unconfirmed.*

  ![Replies you haven't read, in the sidebar](screens/unread.png)

  ![The other chat's tab, with a reply you haven't read](screens/unread-tab.png)

- **A reply is read once its chat is showing in the window in front,** whether it comes while the chat is showing or the chat is shown later. One that comes while another app is in front waits until you come back. *Unconfirmed.*
- **Right-clicking a tab or a workspace's row marks it read, or unread again.** Marking a workspace read reads all its chats, and marking it unread marks the newest reply in its chat last worked in. A chat marked unread stays unread while it's showing, until you go to another chat, workspace or app and come back to it. *Unconfirmed.*

  **A tab's menu, for a chat with a reply nobody has read.** *Unconfirmed.*

  ![A tab's menu](screens/chat-menu.png)

- **`Cmd-Shift-U` marks the workspace showing read, or unread again,** as its row's menu would, and is the key Mail uses for a message. File's Mark as Unread shows it, as `menus.md` says, and no row's or tab's menu does, since a right-click menu shows no keys, as `components.md` says. *Unconfirmed.*
- **The app's icon in the Dock has a badge with how many workspaces have a chat that needs you,** and no badge while no workspace does. What the sidebar shows can then be seen from another app, after its notifications are dismissed. A chat needs you as `settings.md` says under Notifications: while its name is bright here, or while it's stopped short. Two chats in one workspace count once, as one row shows them. It counts what the sidebar shows rather than what was told of. So what already needed you as the app opened counts, and so does the chat you're looking at. Showing a chat reads its reply but answers nothing, so one waiting on you counts until it's answered. It counts the hub the window shows, whose workspaces the sidebar lists. It shows with notifications turned off, since it says how things stand rather than interrupting. A Mac shows it only once the app's notifications are allowed with badges, which the app asks for, as `settings.md` says under Notifications. *Unconfirmed:* counting only the hub showing, and showing with notifications off. *Not built:* a badge on Windows and Linux.

## A chat's cache

- **A clock at a workspace's row's right end says one of its chats' caches is about to expire,** and pointing at it says how soon, for the soonest, as `chats.md` says. It's after the pencil if there is one, so a row's end is always in one order: the pencil, the clock, then the button that archives the workspace under the pointer. Whichever of them show keep that order, with the last of them at the row's right end. It slides aside for the button as the pencil does. It doesn't show while the row says what the workspace is waiting on the hub for, since that's the workspace going or coming back. *Unconfirmed:* its place, and that it doesn't show then.

  **The pointer on a row with something typed in it and a chat whose cache is about to expire: the pencil, the clock, then the button that archives it.** *Unconfirmed.*

  ![A row's pencil, clock and archive button](screens/row-end.png)

## Archiving

- **Pointing at a workspace's row shows a button that archives it,** at the row's right end, in line with its project's button for a new workspace, so a finished workspace can go without opening it first. Only the row under the pointer has one, not even the workspace showing, so the list stays quiet. No name is cut short to keep room for it, so the end of a long name gives way to it only while it shows. It fades in as the name, and a pencil or a clock in its place, make room for it, and out as they take the room back, and it can be pressed from the moment the pointer comes. Pressing it doesn't open the workspace. *Unconfirmed.*

  **Pointing at a row that isn't showing.** *Unconfirmed.*

  ![Pointing at a row that isn't showing](screens/archive-button.png)

- **Right-clicking a row offers Archive too,** below a line, after what a chat's tab offers and Regenerate title, which `workspaces.md` describes. Both archive as `Cmd-Shift-A` does, asking first if there's work it would lose, as `workspaces.md` says. *Unconfirmed.*

  **The menu of the workspace showing, whose other chat has a reply nobody has read.** *Unconfirmed.*

  ![The menu of the workspace showing](screens/workspace-menu.png)

- **Each item in a row's or a tab's menu has an icon.** An envelope marks it unread, and an open one marks it read. A pencil renames it, a pencil with sparks gives it a new title, and a box archives it. *Unconfirmed.*
- **Renaming has no key,** since a Mac has no usual one, and Return, which Finder renames with, sends what's typed in the composer. *Unconfirmed.*
- **`Cmd-Shift-A` archives the workspace showing,** as File's Archive Workspace, which shows the key, does. *Unconfirmed.*
- **Once the workspace showing has been archived, the window shows the first workspace of its project, in the sidebar's order,** as the owner decided, so you stay in the project you were working in. The project counts even if it's collapsed, and stays collapsed. With none left in it, the window shows the workspace at the top of the sidebar, passing over collapsed projects unless that leaves none. Archiving a workspace that isn't showing leaves the one showing. *Unconfirmed:* passing over collapsed projects.

- **While the app is making, archiving or restoring a workspace, it starts none of those,** so a button or key pressed twice does it once, and its buttons that archive are greyed out. A workspace being archived or restored from elsewhere, such as the command line, can't be archived or restored again meanwhile, and the others can. *Unconfirmed.*
- **The workspace being archived says Archiving… at its row's right end, in place of its button,** from the press until it has gone, so it's clear the press took. It says it wherever the pointer is, and whether its button, its menu, `Cmd-Shift-A` or the File menu started it. Its pull request's Archive, if it offers one, says it too. Every window says it, wherever it was asked for, such as from the command line. That's because the workspace's record says it's being archived. *Unconfirmed.*

  **Archiving a row that isn't showing, from its button, once the pointer has left it.** *Unconfirmed.*

  ![Archiving a row that isn't showing](screens/archiving.png)
