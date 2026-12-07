# Editing a file

Typing in a file opened from All files, and saving it to the workspace's worktree. How its lines look and are found in is in `lines.md`, and what an agent's change to it meanwhile does in `merging.md`.

- **A file shown as lines opens ready to type in, with a caret,** with no switch between reading and editing, as the owner decided. A Markdown file's source, an SVG drawing's and an empty file, which shows one empty line, can be typed in, but not a rendered Markdown file, a picture, a video, a file too big to read or a diff's lines. A file over 1 MB, or typed past it, stays plain, as it's shown.

  **A file being typed in, with what's typed not saved yet.**

  ![A file being typed in](../screens/file-editing.png)

- **What's typed is saved on ⌘S, and as the keyboard leaves the lines,** as the owner decided, so nothing typed waits long to be saved. It leaves on a click elsewhere, on opening another file, tab or workspace, on choosing a Markdown file's rendering, and as the window goes to the background. Save in the File menu is ⌘S, greyed out where nothing can be typed. Nothing is sent when nothing changed.
- **The file's bar says `Not saved` at its end while what's typed isn't saved, and `Saving…` while a save is on its way.**
- **What's typed and not saved is kept by the app, not by the hub,** as the owner decided, since it's saved as soon as the keyboard leaves it. So another device doesn't show it. Quitting waits for its save, and one waiting behind it, as `../menus.md` says, and loses what still can't be saved without asking, as the owner decided, since the bar has said so. Quitting from the Dock or at logout saves it too, but waits only a moment for the save, and not for a save behind another, so a slow save can be lost.
- **A save that fails leaves what's typed, and nothing is saved until the person chooses,** as the owner decided. The same bar says why: the file is read-only, isn't there now or would be too big to read once saved, over 4 MB, or the hub was lost or needs updating. Or the worker didn't answer within 30 seconds, or within 2 minutes when reading the file again to merge an agent's change. Or five saves in a row met the file being written, as `the file keeps changing`. `Try again` saves again, as ⌘S does. `Discard` puts back the lines as last read, though a save the hub gave up on may still be written to the worktree.

  **The bar, after a save of a read-only file failed.**

  ![A file whose save failed](../screens/file-not-saved.png)

- **While what's typed can't be saved, its file stays shown,** as the owner decided, so what would be lost is in front of the person. Opening another file, choosing a row in Changes or closing the tab leaves it, its tab's name and the sidebar's marked row. One asked for while a save is on its way shows once it's saved, unless the person types again or brings another tab or workspace in front first. Asking for another replaces it.
- **The file keeps its line endings where nothing was typed, and a line break typed or pasted is written as its first line ends,** such as Windows's CRLF, so only the lines typed change. Enter starts the next line indented as the one it's on, a step in after an opening bracket. Tab and that step are a tab where the file's first indented line starts with one, and four spaces otherwise. A bracket or a quote typed is only itself. ⌘[ and ⌘] stay Back and Forward, doing nothing at either end.
