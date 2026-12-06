# Files

All files, a tab of the sidebar of changes, lists every file in a workspace's worktree. Changes, the sidebar's other tab, lists the files the workspace changes. Clicking a file in All files shows it in the workspace's file tab, the leftmost tab, before its chats. So you can read any file in the worktree, and not only the ones the agent changed. The tabs of the sidebar of changes, and the file bar along the top of the file tab, are in `diff.md`.

- **Clicking a file in All files shows it, as it is in the worktree, in the workspace's file tab.** It takes the place of whatever the tab showed, such as a changed file's diff. Clicking a file in Changes shows its diff in the same tab, in place of the file. So browsing leaves no trail of tabs, as reviewing doesn't.

  **A file opened from All files, with its row in All files marked and its path on the file bar.**

  ![A file opened from All files](screens/file-opened.png)

- **A file open in the file tab is read again when the agent's turn ends, even while you look at something else.** So the file tab shows what the agent changed without your asking. Reading it again leaves the file scrolled where it was. How a file's lines keep their colours while they're read again is in `files/lines.md`.
- **A file that can't be shown says why, in its place.** It says when the file isn't text, an image or a video, and when it's too big to show. It also says when the file is empty, when it's an image that can't be read, and when it has been deleted or moved since All files listed it.
- **A Markdown file or an SVG drawing can show as its source instead, with a switch at the right end of the file bar.** The switch has two icons, Preview and Source, and each names itself in a tooltip. Preview shows a Markdown file rendered, and a drawing as its picture. Source shows the file's numbered lines, as `files/lines.md` says. The choice holds for every Markdown file and drawing, in every workspace, until the app quits. *Not built:* a third choice, Side by side, which shows a Markdown file's lines beside it rendered (#1856).

How All files finds a file, and how each kind of file shows, are in these files:

| File | Covers |
|---|---|
| `files/all-files.md` | Finding a file in All files: what it lists, its folders and icons, and when it's read again |
| `files/lines.md` | A file's lines: how they're coloured, selecting and copying them, the keys, and finding in them |
| `files/markdown.md` | A Markdown file, shown rendered, its links, and the keys that scroll it |
| `files/images-and-videos.md` | An image, an SVG drawing or a video, shown as itself |
