# All files

All files is the first tab of the sidebar of changes, before Changes, which lists the files the workspace changes. All files lists every file in a workspace's worktree, so you can read the code around a change as well as the change, and find any file to open it in the file tab.

- **All files lists every file in the worktree, ignored ones too.** It lists the files git tracks, the new files git doesn't track yet, and the files git ignores. So it shows what's kept beside the code too, such as build output, or the notes and screenshots an agent keeps in `.context`.

  **All files, with the folders of one file open, and `.context`, which git ignores whole, open too.**

  ![All files](../screens/all-files.png)

- **The files show in folders, which start closed,** since a whole repository open at once is too much to look through. Clicking a folder opens it, and clicking it again closes it. In each folder, the folders come first and then the files, each in order of name. A folder that holds nothing but one other folder shares a row with it, shown as `.github / workflows`. Changes shows such folders the same way.
- **Each file has a coloured icon for its kind, as editors show them,** such as Rust's for a `.rs` file, or a crate for `Cargo.toml`. So you can find a file by its look before you read its name. The icons are from Catppuccin, an icon set made for code editors. Each file gets the icon Catppuccin gives its name, so it looks as it does in an editor that uses them. Every folder has the plain folder icon, open or closed.
- **A folder git ignores whole, such as `target` or `node_modules`, is read only when it's opened,** since one can hold hundreds of thousands of files. Opening it lists only what's directly in it, and a folder inside it is listed when you open that one. It's listed again each time it opens. It keeps its own row, rather than sharing one with a folder inside it, so opening it doesn't look like renaming it.
- **A worktree with too many files to list shows only some of them, with a note above the list that says so.** The note says `There are so many files that some aren't shown`. Files git ignores are left out first, then files git doesn't track yet, so a file git tracks is never left out to make room for build output. A folder git ignores whole can show the same note when it's opened, if it holds too many files.
- **While All files shows, its list is read again each time the workspace shows, and when the agent's turn ends while you're looking at the workspace.** All files shows while the sidebar of changes is open with All files as its tab. Showing it, by opening the sidebar or choosing the tab, reads the list again too. So what the agent makes shows up without your asking. Each folder git ignores whole that you've opened, and can still see, is read again too. Folders you opened stay open, even when `docs / spec` becomes two rows once a file is added to `docs` itself.
- **When an agent's turn ends in a workspace you aren't looking at, All files catches up the next time you look, if it shows then.** You look again when you select the workspace again, or bring its window in front of other apps.
