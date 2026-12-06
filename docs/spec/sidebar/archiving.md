# Archiving from the sidebar

Archiving a workspace from its row in the sidebar, and what the window shows afterwards. What archiving does to a workspace, what it keeps, and when it asks first or refuses are in `workspaces.md`, whichever way it was started.

- **Pointing at a workspace's row shows a button that archives it,** at the row's right end, so a finished workspace can go without being opened first. Only the row under the pointer has the button, so the list isn't cluttered with them. Even the workspace showing has one only while the pointer is on its row. Pressing the button archives the workspace without opening it.

  **Pointing at a row that isn't showing.**

  ![Pointing at a row that isn't showing](../screens/archive-button.png)

- **Right-clicking a workspace's row opens a menu that ends with Archive,** which archives the workspace as the row's button does. The menu's other items are in `sidebar/unread.md` and `workspaces.md`.
- **`Cmd-Shift-A` archives the workspace showing,** as Archive Workspace in the app's menus does. That item shows the key, as `menus.md` says.

  | Platform | Where the key archives |
  |---|---|
  | Mac | Wherever the keyboard's focus is. |
  | Linux | Anywhere but in a terminal, where the key is the terminal's Select All. |
  | Windows | Anywhere but in a terminal, where the key is the terminal's Select All. |

- **Once the workspace showing has been archived, the window shows the first workspace of its project,** in the sidebar's order, so you stay in the project you were working in. The project counts even if it's collapsed, and it stays collapsed. With no workspace left in the project, the window shows the workspace at the top of the sidebar, passing over collapsed projects unless every project is collapsed. Archiving a workspace that isn't showing leaves the one showing.
- **While the app is making, archiving or restoring a workspace, it won't start making, archiving or restoring another until that's done,** so a button or a key pressed twice archives once. Meanwhile every row's archive button, and Archive in the pull request's bar, are greyed out. A workspace being archived or restored from elsewhere, such as from the command line, can't be archived or restored here until that's done, and the other workspaces can.
- **A workspace being archived says `Archiving…` at its row's right end, in place of its button,** from the moment the hub says it's being archived until it has gone, so it's clear the press took. That's usually a moment after the press. Until then, the button stays greyed out while the pointer is on the row, and a row the pointer isn't on has neither. The row says `Archiving…` wherever the pointer is, whichever way archiving was started, and in every window, even when it was asked for elsewhere, such as from the command line. While the workspace's pull request's bar offers Archive, the bar says `Archiving…` too.

  **Archiving a row that isn't showing, from its button, once the pointer has left it.**

  ![Archiving a row that isn't showing](../screens/archiving.png)
