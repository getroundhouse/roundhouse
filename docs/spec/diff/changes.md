# The sidebar of changes

The sidebar of changes is the sidebar on the right of a workspace, with the pull request's bar at its top, as `workspaces.md` says. Its Changes tab lists the files the workspace changes against its base, so you can see what the agent has done and open each file to review it.

- **Changes lists every file the workspace changes, with how many lines each adds and removes.** Each file has an icon for how it changed: added, modified, removed or renamed. The Changes tab says how many files there are, so you can see that from either tab.

  **The sidebar of changes, as a list, with a comment on one file.**

  ![The sidebar of changes as a list](../screens/changes.png)

- **A workspace that changes over 5,000 files lists 5,000, with a row at the end that says how many more there are.** The 5,000 are the files git tracks before any it doesn't, so a big folder of generated files doesn't crowd out the agent's edits. Nothing past the 5,000 is read, so clicking the row does nothing.
- **Changes lists the files as they were last read, so showing it reads nothing.** While the workspace's worker runs, as it does through a turn, the list follows the files as they change. Clicking a file reads that file, even when the list is as of an earlier read. Until the files have been read once, nothing is listed.
- **The sidebar is open from the start, and `Cmd-Shift-B` or the button at the right end of the header hides it.** Hiding or showing it does so in every workspace at once, as `Cmd-B` does for the sidebar on the left. Dragging its left edge makes it wider or narrower.

  **The sidebar hidden, with the pull request's number and its action in the header.**

  ![The sidebar of changes hidden](../screens/changes-hidden.png)

- **Two tabs under the pull request's bar, All files and Changes, switch what the sidebar lists.** All files lists every file in the worktree, as `files.md` says. Switching to All files reads its list again, and switching to Changes reads nothing.
- **A workspace that changes nothing shows All files, and one that changes something shows Changes.** An empty list of changes would show nothing, and the files are what there is to read before anything has changed. Each workspace keeps its tab. A tab you click stays until the workspace goes from changing nothing to changing something, since that's when there's something to review.
- **The files show as a list of paths, or in folders, and a button at the right end of the tabs switches between them.** In folders, a folder that holds only another folder shares its row, as `apps / desktop` does, so a deep tree stays short. Clicking a folder closes it. The choice holds in every workspace.

  **The same changes in folders.**

  ![The sidebar of changes in folders](../screens/changes-tree.png)

- **A file with comments shows a comment's icon and how many it has, so you can find them from the list.** A closed folder shows how many the files in it have. A comment on a file the branch no longer changes isn't counted, since the file has no row.
