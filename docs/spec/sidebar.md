# Sidebar

The list down the window's left, of the workspaces on the hub the window shows, by project. It's where you move from one workspace to another, and where Home and Create are.

- **The hub switcher, Home, Create and Search are at the top of the sidebar, in that order, above the workspaces.** The hub switcher chooses which hub's workspaces the window shows, as `sidebar/hub-switcher.md` says. Home shows every workspace in one list in the main pane, as `home.md` says. Home's line is highlighted while Home shows, as the selected workspace's row is.

  **The sidebar while Home shows, with Home highlighted, and a pencil on the workspace selected under Home, which has something typed in it.**

  ![The sidebar while Home shows](screens/sidebar-on-home.png)

- **Create opens the new-workspace dialog for the selected workspace's project.** While Home shows, it opens the dialog for the project Home's list is narrowed to, as `home.md` says. Create is greyed out until there's a project to make a workspace in.
- **Search, under Create, does nothing yet when pressed.** What it will search isn't decided, and #523 is for deciding it. *Not built.*
- **The workspaces are listed by project, under the heading Workspaces.** A project's row has a folder icon, the project's name, and a + button that opens the new-workspace dialog for that project. Its workspaces are listed under it, indented, each with its mark and its title.
- **Add project is written out in words at the right end of the heading,** so it isn't mistaken for the + button on each project's row. While the app is connected to its hub, the heading shows even before there's any project, so Add project is in the same place from the start. While the app isn't connected to its hub, such as while the hub restarts, Add project is greyed out. The heading then shows only over projects already listed. `sidebar/add-project.md` has what Add project opens.
- **An archived workspace isn't listed in the sidebar.** Home lists archived workspaces once you choose to show them, and brings one back, as `home.md` says.

## Its parts

| File | Covers |
|---|---|
| `sidebar/back-and-forward.md` | Going back and forward through the workspaces the window has shown, and to the one above or below |
| `sidebar/hub-switcher.md` | Choosing which hub's workspaces the window shows, and connecting or pairing another |
| `sidebar/add-project.md` | Adding a project from a repository GitHub accounts can see, from an address, or from a folder |
| `sidebar/hiding-and-widening.md` | Hiding either sidebar, and dragging it wider or narrower |
| `sidebar/rows.md` | What a workspace's row says of it: its mark, its lines, and what's at its end |
| `sidebar/order.md` | The order of workspaces and projects, and dragging a project to move it |
| `sidebar/collapsed-projects.md` | Putting a project's workspaces away under its row |
| `sidebar/unread.md` | Seeing which chats have a reply you haven't read or are waiting on you, and marking them read |
| `sidebar/archiving.md` | Archiving a workspace from the sidebar, and where the window goes after |
