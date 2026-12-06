# How a diff shows

A switch at the right end of the file tab's bar chooses how a diff shows. Whichever view shows, what changed is tinted, so a small edit to a long line stands out.

- **The switch shows the diff in one column, side by side, or as the whole file.** Side by side, each removed line is beside the line that took its place. The whole file shows every line, with its changes where they are. The choice holds in every workspace.

  **The same diff side by side.**

  ![A file's diff side by side](../screens/diff-split.png)

  **The same diff as the whole file, with its changes where they are.**

  ![A file's diff as the whole file](../screens/diff-whole-file.png)

- **Switching views keeps what you've opened.** Leaving the whole file shows the folds as they were before. Moving between one column and side by side keeps open what was open.
- **Long lines scroll sideways, while the line numbers stay where they are.** So you can read a long line to its end and still see which line it is.
- **Lines added and removed are tinted green and red, and the words that changed in them more strongly.** So a small edit to a long line stands out. A word that only moved to another line, as when a paragraph is wrapped again, isn't marked.
- **A changed Markdown file's diff can show rendered, a fourth choice on the switch, so a doc reads as it will where it's published.** Each block shows once, where it is. A block the change removed is struck through on red, and one it added is on green. So a block that changed shows as it was, then as it is.

  **A changed spec's diff rendered: an item it changed, as it was and as it is, and a table with a row it changed and one it added.**

  ![A Markdown file's diff rendered](../screens/diff-rendered.png)

- **A rendered diff compares a list item by item, and a table row by row and cell by cell.** So a change to one item or cell doesn't mark the rest. A table shows once, with every row and column either version has. In a row that changed, the words removed are struck through before the words that took their place.
- **Only a Markdown file shows rendered, once both its versions have been read whole.** While Rendered is chosen, any other file shows in one column. A Markdown file too big to be read whole says it can't show rendered. Comments don't show on a rendered diff.
