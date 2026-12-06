# A file's lines

A file's lines in the file tab: how they're numbered and coloured, selecting and copying them, the keys, and finding in them. Any file the tab shows as lines has them, a Markdown file's source and an SVG drawing's too. When they're read again is in `files.md`.

- **Its lines are numbered and highlighted for its language,** with a diff's numbers and colours, and scroll both ways, so a long line can be read to its end. A file that ends in a line break has one more numbered line after its last, an empty one, where an editor would type the next. A big file shows plain at once and in colour once it's highlighted, and one over 1 MB stays plain, since highlighting it would take seconds. *Unconfirmed.*
- **The lines select as an editor's do, and ⌘C copies what's selected, tabs and all.** Dragging selects, double-clicking selects a word and ⌘A selects every line. Copy in the Edit menu does what ⌘C does. A copy keeps the file's line endings, such as Windows's CRLF.
- **Typing, pasting and cutting change nothing,** since the file tab only reads files until saving is built.
- **Lines that can't be edited show no caret,** as the owner decided on 2026-12-06, since a caret says that what's typed goes there. The file tab's lines can't be until saving is built, and a diff's never can. The keys still move one that isn't drawn, as the next rule says, and select from it with Shift.
- **The keys move a caret through the lines as an editor's do, and the view follows it.** The arrows move it a character or a line, Page Up and Page Down a screen, Home and End to its line's start and end, and ⌘↑ and ⌘↓ to the first line and the last. With Shift, each selects as it moves.
- **What's selected stays selected when the file is read again,** since only the lines that changed are replaced. So text selected to copy can still be copied after the agent's turn ends.
- **⌘F opens the chat's find bar at the top right of the lines, over them,** with what's looked for, which match is shown of how many, such as `2 of 3`, and buttons for the match before, the one after, and closing. Find… in the Edit menu does the same. Pressed again, it puts focus back in the bar with what's in it selected. While it shows, the lines have room above the first, so the bar needn't hide one. Closed, it opens again empty, as the chat's does. While the file tab shows something else, such as a Markdown file rendered, Find is greyed out.

  **Finding `repo` in a file, with room above the first line: the first match in view, marked more strongly than the rest.** *Unconfirmed.*

  ![Finding text in a file](../screens/file-finding.png)

- **What's typed is looked for as it's typed, as plain text, ignoring case,** with no pause, since the whole file is here. The count is of every match. The first match shown is the first at or below the top of the view, scrolled into view.
- **Enter or ⌘G goes to the next match, and ⇧Enter or ⇧⌘G to the one before, round from the last to the first,** scrolling it into view. The one shown is marked more strongly than the rest, in the colours the chat marks them with.
- **Escape, or the bar's close button, closes it,** with the keyboard in the bar or in the lines, and the matches stop showing. Focus goes back to the lines.
