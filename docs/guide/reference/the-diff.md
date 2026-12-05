# The diff

The sidebar of changes, the file tab, and comments for the agent.

## The sidebar of changes

The sidebar on the right, under the pull request's bar. It's open from the start, and `Cmd-Shift-B`, or the button at the right end of the header, hides it and shows it again.

Two tabs switch what it lists:

| Tab | Lists |
|---|---|
| **All files** | Every file in the worktree, ignored ones too |
| **Changes** | Every file the workspace changes against its base, with the lines each adds and removes |

- **A workspace that changes nothing shows All files,** and switches to Changes when it first changes something. A tab you click stays.
- **Changes shows as a list of paths, or in folders,** switched by the button at the sidebar's top right.
- **Each changed file has an icon for how it changed:** added, modified, removed or renamed.
- **While the workspace shows, Changes follows its files as they change,** whoever changes them: the agent, your editor or git, once something has started the workspace's worker, such as a turn or a terminal. Until then it lists them as they last were, and nothing is read as you show it. Clicking a file reads it, which starts the worker.
- **A workspace that changes over 5,000 files lists 5,000,** the ones git tracks first, with a row at the end that says how many more there are, such as `1,204 more files not shown`. The Changes tab's count, and the lines added and removed at the right end of the tabs, cover every file.
- **Dragging the sidebar's inner edge changes its width,** from 300px to 800px.

![The same changes in folders](../../spec/screens/changes-tree.png)

## All files

- **Files show in folders, which start closed.**
- **A folder git ignores whole,** such as `target` or `node_modules`, is read only when it's opened.
- **Each file has a coloured icon for its kind,** as editors show them.
- **The list is read again when a turn ends,** so what the agent makes shows up without asking.

![All files](../../spec/screens/all-files.png)

## The file tab

Clicking a file shows it in the workspace's file tab: its diff from Changes, or the file as it is from All files.

- **A workspace has one file tab, always the leftmost.** Clicking another file shows that one in the same tab.
- **It covers the chat until a chat's tab is clicked,** and stays open behind the chats until it's closed.
- **`Cmd-W` closes it while it shows,** and `Ctrl-Tab` comes to it after the last chat.
- **The bar at its top has the file's path,** and a button after it that copies the path while the pointer is on the bar.
- **A file's lines select and copy as an editor's do,** and the arrow keys move through them. Typing changes nothing, since the file tab only reads files, so no caret shows. [Keys](keys.md) lists the keys.
- **`Cmd-F` finds in a file's lines,** in the bar the chat has, as it's typed. What's selected stays selected when the file is read again at the end of a turn.

![Finding text in a file](../../spec/screens/file-finding.png)

## A file's diff

- **Changes show with three lines either side,** and the lines between fold into a row that says how many there are.
- **Arrows on that row show 20 more lines at a time,** or all of them when there are no more than 20.
- **Lines added and removed are tinted green and red,** and the words that changed more strongly.
- **A switch at the right end of the bar** shows the diff in one column, side by side, or as the whole file. Switching between one column and side by side keeps your place, and the find bar open.
- **A diff's lines select and copy as a file's do,** tabs and all. Side by side, what you select keeps to its side, and the two sides scroll as one.
- **`Cmd-F` finds in the lines shown,** in both sides at once side by side. Folded lines aren't found until you open them.
- **A Markdown file's diff can show rendered,** the fourth choice on the switch: what the change removed is struck through on red, and what it added is on green, each where it was. A paragraph that changed shows as it was, then as it is. A table shows once, with only the rows and columns that changed marked, and a row that changed shows once too, with the words it lost struck through before the words that took their place.
- **The file shown is read again when it changes,** whoever changes it.
- **What you've opened stays open** when the diff is read again.
- **A file whose name isn't valid UTF-8, which Linux allows, shows no diff,** and says why in its place. Its row in Changes still shows its lines added and removed.

![A file's diff side by side](../../spec/screens/diff-split.png)

![A Markdown file's diff rendered](../../spec/screens/diff-rendered.png)

## Comments

- **Hover a line and click its add button** to comment on it. `Enter` saves the comment.
- **To dictate, focus the comment and hold Space or `Option-Space`.** Finish dictation keeps the words in the box; `Enter` finishes them and saves. See [Dictate a prompt](../guides/dictate-a-prompt.md).
- **A saved comment shows where it was written,** with `Edit`, `Delete` and `Add to chat`.
- **A file with comments is marked in the sidebar,** with a comment's icon and how many, and so is a closed folder holding one.
- **`Add to chat` puts one comment in the composer,** after what's typed there.
- **The agent reads every comment with Roundhouse's tools** when you ask it to, each with its file and line.
- **A comment stays on the diff until it's deleted.**
- **A line with a comment always shows,** rather than folding away.
- **A comment being written is kept by the hub,** so it's there when the app opens again.

## Changed images

A changed image shows what it was and what it is. One bar above it chooses Side by side, Before, After or Difference.

- **Both sides are drawn at one scale,** so a pixel is in the same place in each.
- **Clicking the image, or Space, flips between Before and After.**
- **Difference shows After faded to grey, with each changed pixel tinted yellow,** and an outline around each place that changed. A strip says how much, such as `3,775 pixels in 7 places`.

![A changed image, side by side](../../spec/screens/image-side-by-side.png)

A changed SVG is compared the same way, as pictures. Source, at the end of its bar, shows its lines, where it takes comments, and Preview, at the end of the diff's views, shows its pictures again. It's the same switch an SVG or a Markdown file has in All files, so a choice in one place holds in the other.

Any other file that isn't text says so, and takes no comments.

## A file opened from All files

- **Its lines are numbered and highlighted for its language.** A file over 1 MB stays plain.
- **A Markdown file shows rendered,** as the chat shows Markdown, and its text is selected as the chat's is, with `Shift` and an arrow too. The switch at the right end of the bar shows its source instead, and the choice holds for every Markdown file until the app quits.
- **An SVG shows as its picture,** with the same switch to its source. Markdown files and changed SVGs in the diff share the choice.
- **Text is shown up to 4 MB, and an image up to 64 MB.**
- **A WebM video plays in the tab,** as one in a reply does, with what kind it is, its size and how long it is above it.
- **Any other video, such as an MP4 or a QuickTime movie, says what it is, with Open in system player,** which opens it in the app your system plays it with. When the workspace is on another machine, the file is copied to this one first.
- **A file shown is read again when a turn ends,** keeping where it's scrolled to.
- **A file that can't be shown says why:** it isn't text, an image or a video, it's too big, it's empty, or it's gone.
