# Diff

A workspace's changes against its base, listed in a sidebar on the right, each file's diff in the workspace's one file tab, and comments on changed lines for the agent. The sidebar's other tab, All files, and a file opened from it, are in `files.md`.

## The sidebar of changes

- **The sidebar on the right lists every file the workspace changes,** with how many lines each adds and removes, and an icon for how it changed: added, modified, removed or renamed. It sits below the pull request's bar, which `workspaces.md` describes.

  **The sidebar of changes, as a list, with a comment on one file.** *Unconfirmed.*

  ![The sidebar of changes as a list](screens/changes.png)

- **The list is the hub's summary of the workspace's changed files, and past 5,000 files a row at its end says how many more there are.** The files git tracks come first, so an unignored folder of generated files doesn't crowd out the agent's edits. The row says `1,204 more files not shown`, or `1 more file not shown`, and nothing past the summary's files is read, so a click on it does nothing. *Unconfirmed.*
- **Nothing is read as Changes shows: it lists what the workspace's summary says, current or as of an earlier read.** A summary that isn't known lists nothing, as a workspace that changes nothing does, until something starts the workspace's worker. What starts it includes a turn, a terminal and its branches moving. One case is a workspace whose worker hasn't run since the hub's cache was emptied. A summary as of an earlier read, as while no worker runs, is listed as it was read, unmarked. A file clicked in it is read on its own, which starts the worker, after which the summary turns current. *Unconfirmed:* the summary as of an earlier read listed unmarked.

  **The sidebar of changes with more files than its summary lists, and the row that says how many more aren't shown.** *Unconfirmed.*

  ![The sidebar of changes with files left out](screens/changes-left-out.png)

- **It's open from the start, so a workspace's changes, or its files, and its pull request are always in view.** The button at the right end of the header and `Cmd-Shift-B` hide and show it in every workspace at once, as `Cmd-B` does the sidebar on the left. The button's tooltip says the key. The choice holds until the app quits, as the choice of list or folders does. It slides open and shut, and its left edge drags to change how wide it is, as `sidebar/hiding-and-widening.md` says. *Unconfirmed.*

  **The sidebar hidden, with the pull request's number and its action in the header.** *Unconfirmed.*

  ![The sidebar of changes hidden](screens/changes-hidden.png)

- **Two tabs under the pull request's bar, All files first and then Changes, switch what the sidebar lists,** level with the chat tabs and drawn as they are. Changes counts the files the workspace changes, so how many there are shows from either tab, and its lines added and removed and the button for list or folders sit at the row's right end while it shows. Switching to All files reads again what it lists, and switching to Changes reads nothing. *Unconfirmed:* all but the order of the tabs.
- **A workspace that changes nothing shows All files, and one that changes something shows Changes,** since an empty list of changes shows nothing, and the files are what there is to read before anything has changed. When a workspace goes from changing nothing to changing something, the sidebar switches to Changes, since that's when there's something to review. That's when its summary next says so, which is within a moment of a file changing while the hub keeps it current, and otherwise mostly at the end of the agent's turn. *Unconfirmed:* each workspace keeps its own tab until the app quits, rather than every workspace sharing one as they share the sidebar's other choices, since which tab suits depends on what the workspace changes. A tab that's clicked stays through later changes, and when its own click is what finds the first change, so only a first change moves it. A workspace whose tab wasn't clicked goes back to All files when its changes go, as they do once they're merged. Neither tab is marked for the moment before a workspace's changes are first read. Changes stands in for All files where All files would say nothing: when the changes can't be read.
- **The files show as a list of paths, or in folders.** The button at the sidebar's top right switches between them. A folder that holds only another folder shares its row, as `apps / desktop`, so a deep tree stays short, and a folder closes to hide what's in it. The choice holds in every workspace until the app quits. *Unconfirmed:* where the button is, and the choice holding.

  **The same changes in folders.** *Unconfirmed.*

  ![The sidebar of changes in folders](screens/changes-tree.png)

- **A folder's name is in the mono font, muted, as a path, and a file's in the body font,** since each changed file is what's read and reviewed, with its lines added and removed beside it. All files, a tree to browse, has every name in mono, as `files.md` says.
- **A modified file's icon is yellow, and the other icons are muted,** with lines added and removed in green and red, as `look.md` says the diff's colours are.
- **A file with comments shows a comment's icon and how many it has, before its lines added and removed,** so it can be found from the list and opened to read them, edit them or add them to the chat. A closed folder shows how many the files in it have, and an open one leaves it to them. A comment on a file the branch no longer changes has no row, so it isn't counted. *Unconfirmed:* the icon, in the muted colour of the row's other icons, and its place.

## The file tab

- **Clicking a file shows its diff in the workspace's file tab, which is always the leftmost tab,** so it's in the same place however many chats are open. A workspace has at most one: clicking another file shows that one in the same tab, so reviewing a branch doesn't leave a tab for every file.

  **The file tab, leftmost, before the chat's tab, with its name in italics.** *Unconfirmed.*

  ![The file tab beside a chat's tab](screens/file-tab.png)

- **The file tab's name is in italics,** as a tab that's replaced rather than added to usually is. *Unconfirmed.*
- **A bar along the top of the file tab names the file, with its path on a raised pill,** its folders muted before its name, as the sidebar shows them, and a renamed file says what it was renamed from. A file opened from All files has the same bar. *Unconfirmed.*
- **The file's path is copied from the bar, with the button after its path, which shows only while the pointer is on the bar,** as the owner decided, rather than from a card on the file tab. The bar already shows the path, so that's where it's copied from. The button keeps its room while it's hidden, so nothing on the bar moves when it shows. A changed image's bar has it too.

  **The button that copies the path, on the bar the pointer is on.** *Unconfirmed.*

  ![The button that copies the path](screens/file-path-copy.png)

- **A file's changes show with git's three lines either side, and the lines between fold into a row that says how many there are,** rather than git's `@@` lines. The row is on the code blocks' surface, `#201b18`, so it stands out from the lines either side without looking raised. Arrows in the row's line numbers show 20 more at a time, up from the change below or down from the change above. They show all of them at once when there are no more than 20 between two changes, so the code around a change can be read without leaving the diff. Each arrow says what it shows when it's hovered. *Unconfirmed.*

  **A file's diff in the file tab, with a comment on a changed line, and the lines far from the change folded.** *Unconfirmed.*

  ![A file's diff with a comment](screens/diff.png)

- **The lines git leaves out are read from the file as it was in the commit the diff was taken from,** since they're the same on both sides, so only the file that shows is read. While it shows, it's read again only when the diff is taken from another commit, or when it couldn't be read before. A file too big to be sent whole, over 4 MB, is read a page of lines at a time instead, as they're to show. Its folds then open as any other file's do. The whole file shows only what's been read of it, with the rest folded. A line over 16 KB read that way shows only its start, ending in an ellipsis. A file that can't be read there at all folds without arrows. *Unconfirmed.*
- **The file the file tab shows is read by itself, in pages of 4 MB of its diff,** so the whole diff isn't read for it. It's read again only when the summary gives it another version, base, status or old path, so a file nobody changed isn't read again at the end of a turn.
- **While Changes lists the hub's summary, a changed file whose name isn't valid UTF-8 says `This file's name isn't valid UTF-8, so its changes can't be shown` in place of its diff,** and nothing is read for it. That's because the name the app is sent has those bytes replaced, so it names no file. Linux allows such a name. Its row keeps that name, and its lines added and removed. *Unconfirmed.*
- **Nothing more is read of a workspace's changes while it's being archived,** since the hub refuses it. A file read before shows as it was read, and any other says `Couldn't read this file's changes`. *Unconfirmed.*
- **What's opened of a file stays open when the diff is read again, and when another file has shown in between.** So the end of a turn doesn't fold away what was being read, and the row at the top of the diff stays where it is. Closing the file tab folds every file again, so one opened afresh shows only its changes. *Unconfirmed:* staying open when the diff is read again, and when another file has shown.
- **A line with a comment always shows, rather than folding away,** and a comment whose line isn't in the file now shows at the end. *Unconfirmed.*
- **A switch at the right end of the bar shows the diff in one column, side by side, or as the whole file,** with its changes where they are. Long lines scroll sideways under the line numbers, which stay where they are, as the comments do, so both sides are in sight side by side. The choice holds in every workspace until the app quits, as the sidebar's do. Leaving the whole file shows the folds as they were, and switching between one column and side by side keeps what's open. *Unconfirmed.*

  **The same diff side by side.** *Unconfirmed.*

  ![A file's diff side by side](screens/diff-split.png)

  **The same diff as the whole file, with its changes where they are.** *Unconfirmed.*

  ![A file's diff as the whole file](screens/diff-whole-file.png)

- **A changed Markdown file's diff can show rendered, as the file tab shows the file,** a fourth choice on the switch. It lets a doc read as it will where it's published, with what changed in it. Each block either version has shows once, where it is. One both have shows as it is now, one the change removed struck through on red, and one it added on green, each with a bar down its left edge. So a block that changed shows as it was, then as it is. A list is compared item by item, so an item that changed doesn't mark the rest. A table both versions have shows once, with every column and row either has, so a cell that changed doesn't mark the table. A column or a row only one has is tinted as a block is, and a row has its bar down its left edge. A row that changed shows once. The words removed from each of its cells are struck through on red, before the words added in their place on green. Both are where they were written, even in inline code or a link's words. A cell whose words can't be put back where they were shows whole as it was, then as it is, in its one row. So does a cell with words that show the same but are written otherwise, as a link's do when it goes elsewhere. A row removed and one added in its place are one row that changed only when they have a cell in common, so a row of a table with one column that changed is removed and added. Columns are matched by their headers, and rows by their cells in the columns both have, as each is written. So a table only spaced differently marks nothing, and a column removed marks only that column. One with no column in common with the table it replaced shows as it was, then as it is. Another file shows in one column while it's chosen, since it has no such view. A file shows rendered once both versions are known whole, so one too big to be read whole says it can't, and comments don't show on it. *Unconfirmed.*

  **A changed spec's diff rendered: an item it changed, as it was and as it is, and a table with a row it changed and one it added.** *Unconfirmed.*

  ![A Markdown file's diff rendered](screens/diff-rendered.png)

- **Lines added and removed are tinted green and red, and the words that changed more strongly,** so a small edit to a long line stands out. The lines removed and the lines added in their place are compared as one text, so a word that only moved to another line, as when a paragraph is wrapped again, isn't marked. A word they share only by chance, between bigger changes, is marked with them, so what's left unmarked is what the change didn't touch. Lines with nothing in common but space have nothing marked, since nothing in them would stand out, and neither do more than 600 words of them, counting space and punctuation as words, which would take a noticeable moment to compare. *Unconfirmed.*
- **The file tab covers the chat and its composer until a chat's tab is clicked,** and stays open behind the chats until it's closed. `Cmd-W` closes it while it shows, rather than the chat behind it, and `Ctrl-Tab` comes to it after the last chat. A reply that comes in the chat it covers is read once that chat shows. *Unconfirmed.*
- **To comment, hover a line and click its add button.** The line stays marked, with its add button showing, while its comment is written below it, on a raised band that fills the diff from edge to edge. The box is wide, with a thin copper edge the whole time rather than a focus ring. Enter saves it. A comment on a line both sides have is on the file as it is now, since that's what the agent reads. *Unconfirmed:* the copper, and where a comment on a line both sides have goes.

  **Writing a comment on a changed line, with one already left below it.** *Unconfirmed.*

  ![Writing a comment](screens/writing-a-comment.png)

- **Comments use the same dictation shortcuts and fine line as prompts,** as `chats.md` says. Focus the comment and hold Space or `Option-Space`. The normal Cancel and Comment or Save buttons give way to recording controls. Finish dictation keeps the words without saving; Enter finishes the last words before saving. Cancel dictation restores the starting text and leaves the comment open. Hiding the diff, changing files, replacing the draft from another client, or starting another comment ends the recording, keeping final text and dropping tentative words.

  A refresh that removes the file's text diff ends dictation too. If its retained comment had focus, the visible file container takes focus, so Space releases and other shortcuts still arrive. When the diff returns, the comment can be focused and dictated into again on the first press.

  ![Dictating a comment](screens/comment-dictation.png)

- **A comment being written on one file is kept while another file shows,** and comes back with its file. The hub keeps it until it's saved or cancelled, so it's there when the app opens again, and in any other client. A change made to it shows there as it reaches the hub, unless something typed here hasn't reached the hub yet. Saving it takes it off the hub as the comment is saved, so no client shows both. A save that fails puts it back in its box. A comment deleted while it's being changed, such as in another client, leaves what was typed in the box as a new comment on its line. *Unconfirmed.*
- **A saved comment shows where it was written, its text where it was typed,** on the same band, with Edit, Delete and Add to chat on its right. Edit opens it in the box again, and saving keeps it in its place. *Unconfirmed:* how Edit works.
- **Add to chat puts a comment in the chat's composer, after what's typed there,** so you can say more with it. The comment stays on the diff until it's deleted, as every comment does.
- **The agent reads the diff's comments with Roundhouse's tools when it's asked to,** such as to address them. Nothing in the app sends them all at once, or counts them all at the top of the sidebar, rather than on each file's row. It reads every saved comment, oldest first, each with its file, its line, whether that's a line the diff removes, and what it says, as Add to chat puts one in the composer. *Unconfirmed:* nothing counting them, what it reads of each, and the order.
- **A changed file that isn't text shows what it was and what it is, rather than git's line saying they differ.** An image shows as it was in the commit the diff was taken from, as Before, and as it is in the worktree, as After. A file the branch adds shows only After, and one it removes only Before. An image Git LFS keeps shows as itself, read from LFS's store, or fetched, rather than as the pointer git holds in its place. That needs git-lfs installed on the worker's machine, as the worktree does to hold the image at all. Any other file says it isn't text, as All files does. It has no lines, so it takes no comments. It's read again when the summary gives it another version, and an image that hasn't changed stays as it's drawn. *Unconfirmed.*
- **A changed image is compared side by side, one side at a time in one place, or as what changed, all from one bar above it.** The bar has its path, the button that copies it, and Side by side, Before, After and Difference at its right end, with Source after them for an SVG drawing, and nothing else, so neither is ever squeezed. The choice holds in every workspace until the app quits, as the choice of list or folders does, but a file opened while Before is chosen starts at After. Both sides are drawn at one scale from their top left, never bigger than they are, so a pixel is in the same place in each and an image that grew looks bigger. *Unconfirmed.*

  **A changed image, side by side.** *Unconfirmed.*

  ![A changed image side by side](screens/image-side-by-side.png)

- **A strip under the bar names each side shown and says what kind of image it is, how many pixels it has and how big a file it is,** as an image opened from All files says. Its text is smaller than the bar's. An example is `Before PNG · 720 × 280 · 5 KB`. Side by side, what the strip says of each side is over its column, so the columns need no captions. A file the branch adds or removes is named Added or Removed. In Difference, both are in one line, as `Before 2200 × 1500 · 395 KB` and `After 2640 × 1720 · 442 KB`, rather than an arrow between what each says. They leave out what kind they are when they're the same. When the bar hasn't room, the path's folders go first, cut from their start to `…/`, then the end of the file's name, and the choices are always whole. What the strip says of each side is cut short at its end. *Unconfirmed.*
- **Before and After show one side at a time, and flipping between them makes what changed jump out,** as the eye catches anything that moves. Clicking the image or pressing Space flips it, so it can be flipped quickly without aiming at the bar. *Unconfirmed.*

  **The same image, After on its own.** *Unconfirmed.*

  ![A changed image, After on its own](screens/image-flip.png)

- **What changed shows After faded to grey, with each pixel that differs from Before tinted yellow, the colour of a modified file,** over what's there, so it can still be read. A thin outline, with a faint wash of the same yellow, goes around each place that changed, since a change of a pixel or two is lost once a big screenshot is drawn small. A pixel differs when any of its red, green, blue or transparency does at all, as the gallery decides a screen no longer matches its image. Only what both images cover is compared: what only one covers, when it changed size, is striped and isn't counted, since every pixel of it would count and say nothing about what changed. Changes up to 16 pixels apart, by the boxes around them, are one place, so a word is one outline rather than one for each letter. Places whose outlines would meet or nearly, at the size the image is drawn, are drawn as one. None is then drawn inside, across or against another. The strip counts them as they are at full size, so the count doesn't change with the window. The strip says how many pixels changed and in how many places at its right end, after a swatch of the yellow, as `3,775 pixels in 7 places`. How big each side is says whether it changed size. The two are compared only once this is chosen, off the main thread, and again only when either changes. *Unconfirmed.*

  **What changed in it, with the badge that moved outlined.** *Unconfirmed.*

  ![What changed in a changed image](screens/image-difference.png)

- **A changed SVG drawing is compared as a changed image is, its picture first, and Source shows its lines,** as the owner decided. That way what an agent changed in a diagram is seen as it's drawn, and its text can still be read and commented on. Each side is drawn at the size it says it is, and Difference compares them pixel for pixel at that size. Source is the last choice on the image's bar, and the only one for a drawing the branch adds or removes. It shows the diff's own views of its lines, with Preview after them, which shows its pictures again. It's one choice with the file tab's Preview and Source, as the owner decided. Source chosen for a Markdown file in All files then shows a drawing's diff as lines too. Neither touches the diff's own views, so a Markdown file's diff still shows as its view says. A file is a drawing by its name, as in All files, and a side that can't be drawn says so. One git holds as binary, such as one kept in LFS, has no lines and so no Source, as any other image hasn't. *Unconfirmed:* how each side is drawn and compared, how one that can't be drawn says so, and going by its name.

  **A changed SVG drawing, side by side.** *Unconfirmed.*

  ![A changed SVG drawing side by side](screens/drawing-side-by-side.png)

