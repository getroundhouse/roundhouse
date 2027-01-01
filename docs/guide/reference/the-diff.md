# The diff

The sidebar of changes, the file tab, and comments for the agent.

On an iPhone or iPad, [open Changes from a chat](../guides/review-its-changes.md#on-an-iphone-or-ipad) to read a diff. The rest of this page describes the desktop app.

## The sidebar of changes

The sidebar on the right, under the pull request's bar, starts open when there's room. Press `Cmd-Shift-B` or click the button at the right end of the header to hide it or show it again. In a narrow window it opens over the workspace. Choose a file or click outside the sidebar to put it away.

Two tabs switch what it lists:

| Tab | Lists |
|---|---|
| **All files** | Every file in the worktree, ignored ones too |
| **Changes** | Files in the selected comparison, starting with the workspace against its base |

- **A workspace that changes nothing shows All files,** and switches to Changes when it first changes something. A tab you click stays.
- **Changes shows as a list of paths, or in folders,** switched by the button beside the line totals.
- **Each changed file has an icon for how it changed:** added, modified, removed or renamed.
- **While the workspace shows, Changes follows its files as they change,** whoever changes them: the agent, your editor or git, once something has started the workspace's worker, such as a turn or a terminal. Until then it lists them as they last were, and nothing is read as you show it. Clicking a file reads it, which starts the worker.
- **A workspace that changes over 5,000 files lists 5,000,** the ones git tracks first, with a row at the end that says how many more there are, such as `1,204 more files not shown`. The Changes tab's count, and the line totals beside the base, cover every file.
- **Dragging the sidebar's inner edge changes its width,** from 300px to 800px.

![The same changes in folders](../../spec/screens/changes-tree.png)

## Comparing changes

- **The base** is the starting point for the diff. Git compares from the common ancestor of that base and the tip. To [choose a different base](../guides/review-its-changes.md#choose-what-to-compare), open the menu above the files. Search by branch or tag name, or enter a commit ID or its unique prefix.
- **After a merge**, the workspace comparison keeps the starting point of the pull request, even after Git fetches the updated base branch. For a workspace based on the stack's destination, that includes the lower pull requests the branch was built on. The comparison includes later commits and local edits on the same branch. If GitHub rebases a stack, your local comparison stays put until you update your branch. Switching branches returns to the usual comparison with the workspace's base.
- **A pull request number** in a stack compares its committed tip with its own base. You can select open, merged and closed pull requests. Its diff is read-only. Click **Checkout** to include local edits again and comment on the workspace's changes.
- **Shift-click or drag** between two numbers to compare them. The lower one is the base. With the stack focused, use the arrow keys to move the tip, `Shift` and an arrow to move the base, or `Home` to return to the workspace.
- **Update** is available in a project linked to your own checkout when its local default branch is behind its remote. It fast-forwards that branch to the remote commit Git last fetched. If Update is disabled, update the branch yourself or pick the remote as the base. A managed clone offers workspace branches and remote branches.

## All files

- **Files show in folders, which start closed.** A link in a chat to a folder, or to a file in one, opens the folders on the way to it, as [Links to files](chats/what-a-chat-shows.md#links-to-files) says.
- **A folder git ignores whole,** such as `target` or `node_modules`, is read only when it's opened.
- **Each file has a coloured icon for its kind,** as editors show them.
- **The list is read again when a turn ends,** so what the agent makes shows up without asking.

![All files](../../spec/screens/all-files.png)

## A file's menu

On desktop, right-click a file or a folder in All files or Changes, its chip in a chat, or the file tab.

| Choice | What it does |
|---|---|
| **Open diff** | Opens what the workspace changes in the file, from Changes or an edit's chip |
| **Open file** | Opens the file as it is now |
| **Show in All files** | Opens the folders on the way to it in All files, without opening the file |
| **Add to prompt** | Writes its path where the caret was in the composer, and leaves the caret after it to type on |
| **Copy path** | Copies its path from the top of the worktree |
| **Copy full path** | Copies its path from the top of the disk it's on |
| **Show in Finder** | Shows it in Finder. It's **Show in File Explorer** on Windows and **Show in file manager** on Linux |
| **Open in default app** | Opens it in the app your computer uses for that kind of file |
| **Close tab** | Closes the file tab |

Each menu has only the choices that work there. For a workspace on another machine, that leaves out Show in Finder and Open in default app, since your computer can't reach its files.

## The file tab

Clicking a file shows it in the workspace's file tab: its diff from Changes, or the file as it is from All files.

- **A workspace has one file tab, always the leftmost.** Clicking another file shows that one in the same tab.
- **File and Diff** switch between the current file and its workspace diff when both exist. Clicking the filename on a [successful edit](../guides/inspect-an-edit.md) opens the workspace diff. Switching to Diff saves any edits you made in File.
- **It covers the chat until a chat's tab is clicked,** and stays open behind the chats until it's closed.
- **`Cmd-W` closes it while it shows,** and `Ctrl-Tab` comes to it after the last chat.
- **The bar at its top has the file's path,** and a button after it that copies the path while the pointer is on the bar. A path too long for the bar loses its first folders, and shows whole while the pointer rests on it. A file git ignores has a mark before its path, which says **Ignored by Git** while the pointer rests on it, however the file was opened.
- **A file's lines select and copy as an editor's do,** and the arrow keys move through them. [Keys](keys.md) lists the keys.
- **A [link to one or more lines](chats/what-a-chat-shows.md#links-to-files) opens the source with those lines highlighted.** Press Escape to clear the highlight and keep your place.
- **A line too long for the tab wraps onto the rows under it,** in a file and in every view of a diff that shows lines. Its number stays on its first row.
- **Side by side, a line that takes fewer rows than the line beside it has blank rows under it,** so the lines after them stay level.
- **The `…` button at the right end of the bar opens a menu with Wrap lines,** ticked while they wrap. Untick it and a long line runs past the edge, and the lines scroll sideways. It covers every file and diff in every workspace, and stays as it is after the app quits.
- **`Cmd-F` finds in a file's lines,** in the bar the chat has, as it's typed. What's selected stays selected when the file is read again.

![Finding text in a file](../../spec/screens/file-finding.png)

## Editing a file

A file outside the worktree opens from chat with its path, machine and a warning. You can search and copy text without enabling edits. In a Markdown or SVG preview, click the code icon to inspect the source. Choose **Edit file** to start typing. From a preview, **Edit file** takes you straight to the source. Switching to chat and back keeps editing enabled until you close the file or open another.

Outside the worktree, a Markdown preview shows Mermaid diagrams and images embedded as data. Web links open in your browser. The preview doesn't open local file links or load images or videos from disk.

![A skill on Studio outside the worktree, with Edit file above the preview](../../spec/screens/outside-skill.png)

The usual save rules apply. If your edits conflict with another change, **Use the version on disk** drops your edits. You're changing the file on that machine, so your edits won't appear in this workspace's diff. **All files** still lists only the worktree.

A file opened from All files can be typed in, as in an editor, with a caret. A diff's lines can't, and nor can a Markdown file while it shows rendered, a picture or a file over 6 MB.

- **What you type is saved when you press `Cmd-S`, or choose Save in the File menu,** and when you leave the lines: a click elsewhere, another file, tab or workspace, or another app in front. Until then the file's bar says `Not saved`, and `Saving…` while it's on its way.
- **Only the lines you typed in are saved,** so what the agent changed in other lines meanwhile stays.
- **What you type isn't on the hub until it's saved,** so another device doesn't show it. Quitting saves it first, and waits for the save, but what can't be saved, such as what clashes with the agent's change, is lost unless you choose first. Quitting from the Dock, or as the Mac logs out, saves it too, but waits only a moment, so a slow save can be lost.
- **When the agent changes the file you're typing in, its change comes in under what you typed,** with your caret where it was, where it changed other lines, even the very next one.
- **When it changed the same lines, what you typed stays,** and a bar over the lines offers `Use the worktree's version`, which drops what you typed, and `Save mine over it`. That saves what you typed where the two touch, with the agent's change everywhere else. Where you both replaced lines with as many, only the lines you both replaced touch. A line you put in next to a line the agent changed doesn't touch it. One you put in among lines it took away, or replaced with more or fewer, does, and so does one you both put in at the same place. Where either of you took lines away, or put in more or fewer than were there, what you typed wins across the whole run of lines you both changed. If a very large file changed too much to compare in time, the bar shows however far apart the changes are, and `Save mine over it` saves what you typed whole, without the agent's change. Nothing is saved until you choose.
- **A save that fails says why on the same bar,** and what you typed stays. It may be that the file is read-only, that it kept changing through five saves in a row, or that the worker didn't answer within 30 seconds. `Try again` saves it again, as `Cmd-S` does then, and `Discard` puts back the lines as they were read, though a save that wasn't answered may still have been written. Nothing is saved until you choose.
- **While what you typed can't be saved, the file stays in the tab.** Opening another file, a change in Changes or closing the tab leaves it where it is, so you choose first. Another file you open while a save is on its way shows once it's saved, unless you type again or bring another tab or workspace in front first.
- **`Cmd-Z` takes back what you typed,** after the agent's change too, but never the agent's change. `Cmd-[` and `Cmd-]` still go back and forward, rather than moving the line in or out.
- **Lines keep their endings,** such as Windows's CRLF, and a line break you type is written as the file's first line ends.

![A file being typed in](../../spec/screens/file-editing.png)

![The bar after the agent changed a line you typed in](../../spec/screens/file-conflict.png)

![The bar after a save failed](../../spec/screens/file-not-saved.png)

## A file's diff

- **Changes show with three lines either side,** and the lines between fold into a row that says how many there are.
- **Arrows on that row show 20 more lines at a time,** or all of them when there are no more than 20.
- **Lines added and removed are tinted green and red,** and the words that changed more strongly.
- **The icons beside File and Diff** show the diff in one column or side by side. Switching layouts keeps your place and leaves the find bar open.
- **The arrows to the left of those icons** show all unchanged lines or collapse them again. They work in either layout. A rendered diff always shows the whole file, so it has no arrows.
- **A diff's lines select and copy as a file's do,** tabs and all. Side by side, what you select keeps to its side, and the two sides scroll as one.
- **`Cmd-F` finds in the lines shown,** in both sides at once side by side. Folded lines aren't found until you open them.
- **Click the eye to see a Markdown diff rendered.** The text the change removed is struck through on red, and what it added is on green, each where it was. A paragraph that changed shows as it was, then as it is. A table shows once, with only the rows and columns that changed marked, and a row that changed shows once too, with the words it lost struck through before the words that took their place.
- **The file shown is read again when it changes,** whoever changes it.
- **What you've opened stays open** when the diff is read again.
- **A file whose name isn't valid UTF-8, which Linux allows, shows no diff,** and says why in its place. Its row in Changes still shows its lines added and removed.

![A file's diff side by side](../../spec/screens/diff-split.png)

![A Markdown file's diff rendered](../../spec/screens/diff-rendered.png)

## Comments

You can comment on the source of any text file in the workspace, including a file opened from a link. **File** and **Diff** show the same comments on current lines. A comment that covers only removed lines appears in **Diff** alone.

- **Click the `+` beside a line** to comment on it. Drag from the `+` to [comment on several lines](../guides/comment-on-lines.md#comment-on-a-block). `Enter` saves the comment.
- **To dictate, focus the comment and hold Space or `Option-Space`.** Finish dictation keeps the words in the box; `Enter` finishes them and saves. See [Dictate a prompt](../guides/dictate-a-prompt.md).
- **A saved comment stays beside its lines.** Open the **…** menu beside **Add to chat** and choose **Edit** or **Delete**.
- **A file with comments is marked in the sidebar,** with a comment's icon and how many, and so is a closed folder holding one.
- **`Add to chat` puts one comment in the composer,** after what's typed there.
- **The agent reads every comment with Roundhouse's tools** when you ask it to, each with its file and line numbers.
- **A comment stays in the workspace until it's deleted.**
- **Lines with a comment stay visible** when you collapse unchanged lines.
- **A comment being written is kept by the hub,** so it's there when the app opens again.

## Changed images

A changed image shows what it was and what it is. One bar above it chooses Side by side, Before, After or Difference.

- **Both sides are drawn at one scale,** so a pixel is in the same place in each.
- **Clicking the image, or Space, flips between Before and After.**
- **Difference shows After faded to grey, with each changed pixel tinted yellow,** and an outline around each place that changed. A strip says how much, such as `3,775 pixels in 7 places`.

![A changed image, side by side](../../spec/screens/image-side-by-side.png)

A changed SVG is compared the same way, as pictures. Choose Source to see the lines and comment on them. Click the eye to see the pictures again. It's the same switch an SVG or a Markdown file has in All files, so a choice in one place holds in the other.

Any other file that isn't text says so, and takes no comments.

## A file opened from All files

- **Its lines are numbered and highlighted for its language.** A large file can appear in plain text first. If highlighting takes too long, the text stays plain.
- **A Markdown file shows rendered,** as the chat shows Markdown, and its text is selected as the chat's is, with `Shift` and an arrow too. The code icon shows its source instead, and the choice holds for every Markdown file until the app quits.
- **Click a file link in a worktree Markdown file to open it in the same tab.** A relative path starts in the Markdown file's folder, and a leading `/` starts at the top of the worktree. A web link opens in the browser.
- **A Markdown file in the worktree shows the images and videos it points to there,** as they are now, and draws its Mermaid diagrams as a reply does. An address is from the file's folder, or from the top of the worktree when it starts with `/`. One on the web, or outside the worktree, doesn't show. A picture is read again as each turn ends, so one the agent changed shows as it is.
- **An SVG shows as its picture,** with the same switch to its source. Markdown files and changed SVGs in the diff share the choice.
- **An image opens whole, fitted to the tab,** and no bigger than a point to each of its pixels. Pinch to zoom it, or turn the wheel with `Cmd` held, and drag it or turn the wheel to move it. The bar says the zoom, and its switch goes back to Fit, or to 100%, where each of the image's pixels is on one of the screen's. [Keys](keys.md#an-image) has its keys.
- **Text is shown up to 6 MB, and an image up to 64 MB.**
- **A WebM video plays in the tab,** as one in a reply does, with what kind it is, its size and how long it is above it.
- **Any other video, such as an MP4 or a QuickTime movie, says what it is, with Open in system player,** which opens it in the app your system plays it with. When the workspace is on another machine, the file is copied to this one first.
- **A file shown is read again within a moment of changing,** keeping where it's scrolled to, so what the agent writes shows as it writes it. A file git ignores, one reached through a link, or one past the 5,000 files Changes lists, is read again when a turn ends. An image keeps its zoom as it's read again.
- **A file that can't be shown says why:** it isn't text, an image or a video, it's too big, it's empty, or it's gone.
