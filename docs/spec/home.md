# Home

Every workspace in one list, to find one, and to see where they all stand without opening each.

- **Home, at the top of the sidebar, shows every workspace in one list in the main pane, beside the sidebar.** Picking a workspace from the list shows it in the main pane and puts Home away, as picking its row in the sidebar does. If you were looking at a workspace when you opened Home, it stays selected under Home, out of sight. A reply that comes in one of its chats meanwhile stays unread. Its keyboard shortcuts do nothing, since you can't see what they'd change.

  **Home, listing every workspace, each with its mark, its name, the lines it changed, its project and its button to archive it.** *Unconfirmed.*

  ![Every workspace, the one last worked in first](screens/home.png)

- **Each row is a workspace, with its mark, its name and its project.** The mark is the half circle of dots that shows a workspace's status, as in the sidebar. A workspace still being made isn't listed until it's ready, since there's nothing to open yet.
- **A row shows where its workspace stands, as its row in the sidebar does.** Its name is bright when the workspace has a reply nobody has read, or waits on an approval, and every other name is muted. The row shows how many lines the workspace has added and removed. When the cache of one of its chats is about to expire, the row says how many minutes it has left. With several, the row gives the soonest.

  **A workspace with a reply nobody has read, and one waiting on an approval, at full brightness among muted names.** *Unconfirmed.*

  ![Names with replies nobody has read](screens/home-unread.png)

- **A row's button archives its workspace, and Home stays showing.** Until the workspace is archived, its row says `Archiving…` where the button was. It says so wherever the archiving was asked for, in this window or another.
- **Archived workspaces are listed on Home and nowhere else, once you choose to show them, and clicking one brings it back.** An archived workspace's row has a button that restores it, where other rows have the one that archives them, and pressing it brings the workspace back too. Until the workspace is back, its row says `Restoring…` where the button was, wherever the restoring was asked for. Once it's back, the window that brought it back shows it, which puts Home away.
- **The search along the top narrows the list as you type,** to the workspaces whose name or branch has what's typed, whether in capitals or not. It's at the left of the bar along Home's top, which also holds the list's choices and Create. While Home shows, what you type goes into the search, since the workspace's composer is out of sight.

  **A search, narrowing the list as it's typed.** *Unconfirmed.*

  ![Home narrowed by a search](screens/home-search.png)

- **Beside the search, you choose what the list shows and its order.** The list can show every project's workspaces, or only one project's. It can hide archived workspaces, show them as well, or show only them. It's sorted by when someone last worked in each workspace, as the sidebar's Last active is, or else by when each was made, newest first, or by name.
- **Home shows what it showed the last time it was open,** with the same search, choices and order, for as long as the app stays open. Once the app quits, they're forgotten.
- **The list's order holds still while you use it, and its rows slide as it changes, as the sidebar's do.** While the pointer moves over the list, and for a second and a half after it stops, a workspace someone works in doesn't move up. So a row doesn't move out from under a click. Once the pointer rests, the list takes its new order, even with the pointer still on it. Typing in the search lists the workspaces in their new order at once. As a search is typed, the rows it keeps go straight to their places, rather than sliding at every key. When Home shows again, each row is already in its new place, rather than sliding there from where it was when Home last showed.
- **Create, at the end of the bar, opens the new-workspace dialog for the project the list shows,** or else for the selected workspace's project. The workspace it makes shows in the main pane, which puts Home away. The sidebar's Create and `Cmd-N` do the same while Home shows.
