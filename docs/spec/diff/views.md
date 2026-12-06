# How a diff shows

A switch at the right end of the file bar, along the top of the file tab, chooses how a diff shows. How its lines are tinted, selected, scrolled side by side and found in is in `diff/lines.md`.

- **The switch shows the diff in one column, side by side, or as the whole file.** Side by side, each removed line is beside the line that took its place. The whole file shows every line, with its changes where they are. The choice holds in every workspace until the app quits.

  **The same diff side by side.**

  ![A file's diff side by side](../screens/diff-split.png)

  **The same diff as the whole file, with its changes where they are.**

  ![A file's diff as the whole file](../screens/diff-whole-file.png)

- **Switching views keeps what you've opened.** What you've opened is the folded lines you opened with a fold's arrows, as `diff/file-tab.md` says. Leaving the whole file shows the folds as they were before. Moving between one column and side by side keeps open what was open, the line at the top of the view, and the find bar that `Cmd-F` opens, with what it's looking for, as `diff/lines.md` says.
- **In one column, long lines scroll sideways, while the line numbers and the comments stay where they are.** So you can read a long line to its end and still see which line it is. The whole file shows in one column, so it scrolls the same way. Side by side, the two sides scroll as one, as `diff/lines.md` says.
- **A changed Markdown file's diff can show rendered, a fourth choice on the switch, so a doc reads as it will where it's published.** The choice is named Rendered. Each paragraph, heading, list or table shows where it is in the file. One the change kept shows once, as it is. One it removed is struck through on red, and one it added is on green, so one it changed shows as it was, then as it is.

  **A changed spec's diff rendered: an item it changed, as it was and as it is, and a table with a row it changed and one it added.**

  ![A Markdown file's diff rendered](../screens/diff-rendered.png)

- **A rendered diff compares a list item by item, and a table row by row and cell by cell.** So a change to one item or cell doesn't mark the rest. A table both versions have shows once, with every row and column either has. In a row that changed, the words removed are struck through before the words that took their place. A table with no column in common with the one it replaced shows as it was, then as it is.
- **Only a Markdown file shows rendered.** While Rendered is chosen, any other file shows in one column. A Markdown file too big for the app to fetch whole says it can't show rendered. Comments don't show on a rendered diff.
