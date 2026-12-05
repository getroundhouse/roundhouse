# Files

All files, the sidebar on the right's list of every file in a workspace's worktree, and a file opened from it in the workspace's file tab. The tabs that switch the sidebar between the changes and All files are in `diff.md`.

## All files

- **All files lists every file in the worktree, ignored ones too.** It lists tracked, new and ignored files, so the code around a change can be read as well as the change. So can what's built or kept beside it, such as `.context`.

  **All files, with the folders of one file open, and `.context`, which git ignores whole, open too.** *Unconfirmed.*

  ![All files](screens/all-files.png)

- **A folder git ignores whole, such as `target` or `node_modules`, is read only when it's opened,** one level at a time, and again each time it opens, since one can hold hundreds of thousands of files. It keeps its own row rather than sharing one with a folder inside it, so opening it doesn't look like renaming it. *Unconfirmed.*
- **A worktree with more than 50,000 files lists 50,000 of them, under a note that says `There are so many files that some aren't shown`.** Ignored files are left out first, and then new ones, so a file git tracks is never left out to make room for build output. A folder that's read when it's opened lists at most 50,000 of what's directly in it, under the same note. *Unconfirmed.*
- **Each file has a coloured icon for its kind, as editors show them,** such as Rust's for a `.rs` file or a crate for `Cargo.toml`. A file can then be found by its look before its name is read. Every folder has the plain folder, open or closed, whatever it holds. They're the MIT-licensed Catppuccin icons, and each name gets the icon Catppuccin's own list gives it, so they look as they do in an editor that uses them. They're only in All files, since Changes is about how each file changed, and the file tab has the plain file icon whichever it shows. *Unconfirmed:* how a name is matched to the list, by its name, then by its longest extension, then by the few patterns editors know a kind of file by, such as `Dockerfile.api` and `app.log.1`, in any case.
- **The files show in folders, which start closed,** since a whole repository open at once is too much to look through. Folders come first, then files, each by name, and a folder that holds only another folder shares its row, as `.github / workflows`, as they do in the changes. *Unconfirmed.*
- **Every name in All files is in the mono font, a file's as a folder's,** at the size of a folder's in Changes, since the list is a tree of paths to browse, as an editor's or a terminal's is. A folder's is muted and a file's in the text colour, so the files, which open, stand out.
- **A folder's row is its icon and its name, with no chevron, as in an editor's tree of files.** The icon opens as the folder does. What it holds starts under its name, so each level sits a step in from the one it's in. Changes keeps its chevrons. *Unconfirmed:* a line down what an open folder holds, under its icon, as in Changes.
- **The list is read again when All files shows, when the workspace shows, and when a turn ends while it's on screen.** So is each open folder in view that's read when it opens. What the agent makes then shows up without asking. The folders open stay open, even when a new file splits a row of folders in two. A workspace whose turn ends while it isn't on screen reads its list once it is, rather than every workspace's being read at every turn. *Unconfirmed.*

## A file opened from All files

- **Clicking a file shows it as it is in the worktree, in the workspace's file tab,** in place of whatever the tab showed. Clicking a file in Changes shows its diff there in place of the file. So one tab holds either, and browsing leaves no trail of tabs, as reviewing doesn't. Its row is marked while it shows, and its path is above its lines, on the bar a diff has, as `diff.md` says. *Unconfirmed:* the row marked, and the path above.

  **A file opened from All files.** *Unconfirmed.*

  ![A file opened from All files](screens/file-opened.png)

- **Its lines are numbered and highlighted for its language, as a diff's are,** and scroll both ways, so a long line can be read to its end. A big file shows plain at once and in colour once it's highlighted, and one over 1 MB stays plain, since highlighting it would take seconds. *Unconfirmed.*
- **A Markdown file shows rendered, in the chat's column, as the chat draws Markdown,** so a README or a doc the agent wrote reads as it will where it's published. It selects and copies as a reply does, each block a blank line apart. A switch at the right end of the bar above it, where a diff keeps its views, shows its source instead, its lines as any file's. Every workspace shares the choice until the app quits, as it does a diff's. An SVG drawing shares it too, as the rule on images says. A file is Markdown by its name, ending `.md` or `.markdown`. A link in it opens as one in a reply does, and an image it points to shows nothing. *Not built:* showing the worktree's images, and opening a link to another of its files in the file tab, which meanwhile is handed to the system as it's written, as one in a reply is. *Unconfirmed:* everything else in this rule.

  **A Markdown file opened from All files, rendered.** *Unconfirmed.*

  ![A Markdown file rendered](screens/markdown-opened.png)

  **The same file's source, with the switch on Source.** *Unconfirmed.*

  ![A Markdown file's source](screens/markdown-source.png)

- **A rendered Markdown file scrolls with the keys a chat does, and `Option-Up` and `Option-Down` step it to the heading before and the one after, with the heading at the top,** as they step a chat between its prompts. Up and down scroll it a line, Page Up and Page Down a screen, and Home and End go to its top and bottom. With Shift, `Option-Up` and `Option-Down` move the end of what's selected to that heading. *Unconfirmed.*
- **A file shown is read again when a turn ends,** keeping where it's scrolled to, and its colours until the new ones are ready, so it shows what the agent changed. An image keeps its zoom and the part of it that shows. *Unconfirmed.*
- **An image opens as itself, whole: a point to each of its pixels, or smaller to fit the tab.** That way a screenshot an agent saved can be looked at without leaving the app. At the other end of its path, it says what kind it is, how many pixels it has and how big a file it is. What it is goes by what the file starts with, not its name, as an attachment's does. It's sent whole up to 64 MB, since half an image is no use, where text stops at 4 MB. It sits on a checkerboard, so what's clear in it shows as clear. A thin edge goes round it, so one the colour of the pane still shows where it ends. A GIF holds still on its first frame, so an idle window draws nothing. *Unconfirmed.*

  **An image opened from All files.** *Unconfirmed.*

  ![An image opened from All files](screens/image-opened.png)

- **An image zooms and moves, so one far bigger than the tab can be read at its own size,** such as a design's board of 6,000 by 26,000 pixels. Pinching zooms it about the pointer, and so does the wheel with `Cmd` held, which is `Ctrl` on Windows and Linux. The wheel alone moves it, and so does dragging it. It zooms from fitted up to 800%, and moves until its edge is as far inside the tab's as a fitted image's is. An SVG drawing and a video don't zoom. *Unconfirmed.*

  **An image taller than the tab at 100%, moved down to its foot.** *Unconfirmed.*

  ![An image at 100%, moved to its foot](screens/image-zoomed.png)

- **The zoom counts the screen's pixels, so at 100% each pixel of the image is on one of the screen's.** That's the one size at which nothing is blended, whatever the screen's scale. An image made at two pixels to a point, as a Mac's screenshots are, is then as big as what it shows was. An image that opens with a point to each pixel says 200% on such a screen, and zooms out to 100%. *Unconfirmed.*
- **The bar says the zoom after what the image is, and ends in a switch of Fit and 100%,** where a drawing's has Preview and Source. Fit shows the image whole again, and keeps it fitted as the tab's size changes. 100% zooms about the middle of what shows. Neither is on at any other zoom. *Unconfirmed.*
- **`Cmd-=` zooms an image in a step and `Cmd--` out, `Cmd-0` goes to 100% and `Cmd-9` to fitted,** as a Mac's own apps have them. A step doubles or halves the image's own pixels, as 25%, 50%, 100% and 200%, since those are the sizes it's sharpest at, and the smallest is fitted. The keys are the image's only while it shows and has the keyboard. *Unconfirmed.*
- **An image is drawn however many pixels it has,** in pieces where it has more than the GPU holds as one picture, which is 16,384 a side on a Mac. Zoomed out, it's drawn from smaller copies of it, each pixel the average of the four it stands for, so thin lines don't break up. A changed image's sides in the diff are drawn the same way, and so is an image opened from a chat or a proposal, which is the same view. *Unconfirmed.*

- **An SVG drawing shows as its picture, as an image does, at the size it says it is, as sharp as the screen allows.** A diagram or an icon an agent drew is then seen as it's drawn. Beside what it is, it has the switch a Markdown file has, which shows its source instead, as the owner asked. The two share the choice, and so does a drawing's diff, as the owner decided and `diff.md` says. A file is a drawing by its name, ending `.svg`, as a Markdown file is. It goes by the name because the worker sends it as the text it is. One that can't be drawn, or has no size, shows only as its lines. It's made safe before it's drawn, as one a reply points to is, so it shows no other file it names. *Unconfirmed:* going by its name, and the lines of one that can't be drawn.

  **An SVG drawing opened from All files.** *Unconfirmed.*

  ![An SVG drawing opened from All files](screens/drawing-opened.png)

- **A video plays in the tab if it's a WebM the app plays, as one in a reply does.** The app plays a WebM in VP8 or VP9. The video plays from its first frame, as big as it is or smaller to fit the tab with its bar, never bigger. At the other end of its path, it says what kind it is, how many pixels it has, how long it is and how big a file it is, as `WebM · 800 × 500 · 0:02 · 14 KB`. It's read from the hub a part at a time as it plays. So a big one starts at once if it says at its start where what it holds is, as one ffmpeg writes does. Otherwise it starts once it's been read through to find that. What it is goes by what the file starts with, as an image's does. *Unconfirmed.*

  **A recording opened from All files.** *Unconfirmed.*

  ![A video opened from All files](screens/video-opened.png)

- **Another video, such as an MP4 or a QuickTime movie, or a WebM the app can't play, says what it is, with Open in system player.** It says as much of what it is as its file says. The button opens the video in the app the system plays it with, as the owner decided. It's handed to the system because an agent's recordings are WebM, and the system's player plays what else the person has. It's opened where it is when the hub, and the workspace's worker, are on this machine, if its name says the kind it is. The name matters since the system picks the app by it. Otherwise a copy is read from the hub first, as the owner decided for a hub on another machine. The copy is named for its kind, and kept in the system's temporary files until another is opened or the tab goes. *Unconfirmed:* what it says, opening it where it is only by a name of its kind, and the copy's home.

  **An MP4 opened from All files.** *Unconfirmed.*

  ![A video for the system's player opened from All files](screens/video-for-the-system.png)

- **A file that can't be shown says why, in its place.** It says it isn't text, an image or a video, or it's too big to send at once. Or it says it's empty, it's an image that can't be read, or it's gone since it was listed. *Unconfirmed.*
