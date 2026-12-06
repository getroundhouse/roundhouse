# The sidebar of changes

The sidebar of changes is the sidebar on the right of a workspace, with the pull request's bar at its top, as `workspaces.md` says. Its Changes tab lists the files the workspace changes against its base, so you can see what the agent has done and open each file to review it.

- **Changes lists every file the workspace changes, with how many lines each adds and removes.** Each file has an icon for how it changed: added, modified, removed or renamed. The Changes tab's label says how many files there are, so the count shows even while All files is open. While Changes shows, the right end of the tabs' row says how many lines the files add and remove in all.

  **The sidebar of changes, as a list, with a comment on one file.**

  ![The sidebar of changes as a list](../screens/changes.png)

- **A workspace that changes over 5,000 files lists 5,000, with a row at the end that says how many more there are.** Files git tracks are kept first, and files it doesn't track fill what's left, so a big folder of generated files doesn't crowd out the agent's edits. The row can't be opened to list the rest. The tab's count and the lines added and removed include the files left out.
- **Changes shows at once, with the files as they were when the list was last brought up to date.** While the workspace shows and its worker runs, as it does while the agent works, the list updates as files change. Otherwise the list can be from before, and clicking a file still shows that file as it is now. Until the list is first known, Changes shows no files, as it does for a workspace that changes nothing.
- **The sidebar is open from the start, and `Cmd-Shift-B` or the button at the right end of the workspace's header hides it.** Hiding or showing it does so in every workspace at once, and holds until the app quits. Dragging its left edge makes it wider or narrower.

  **The sidebar hidden, with the pull request's number and its action in the header.**

  ![The sidebar of changes hidden](../screens/changes-hidden.png)

- **Two tabs under the pull request's bar, All files and Changes, switch what the sidebar lists.** All files lists every file in the worktree, as `files/all-files.md` says. Switching to All files lists the worktree's files afresh, and switching to Changes shows the list it already has.
- **A workspace that changes nothing shows All files, and one that changes something shows Changes.** An empty list of changes would show nothing, and the files are what there is to read before anything has changed. Each workspace keeps its tab until the app quits. A tab you click stays until the workspace goes from changing nothing to changing something after your click. A change already there when you click, even one not listed yet, doesn't move it. Until a workspace's changes are first known, neither tab shows as chosen. A workspace whose changes can't be read at all shows Changes until they can be.
- **The files show as a list of paths, or in folders, and a button at the right end of the tabs switches between them.** In folders, a folder that holds only another folder shares its row, as `apps / desktop` does, so a deep tree stays short. Clicking a folder closes it. The choice holds in every workspace until the app quits.

  **The same changes in folders.**

  ![The sidebar of changes in folders](../screens/changes-tree.png)

- **A file with comments shows a comment's icon and how many it has, so you can find them from the list.** A closed folder shows how many the files in it have. A comment on a file the branch no longer changes isn't counted, since the file has no row.
