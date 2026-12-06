# A diff's lines

A diff's lines in the file tab, in one column, side by side or as the whole file: how they're tinted, selecting and copying them, scrolling the two sides, finding in them, and the rows between them. What a diff shows and its folds are in `diff/file-tab.md`, and its comments are in `diff/comments.md`.

- **Lines added and removed are tinted green and red, and the words that changed more strongly,** so a small edit to a long line stands out. The lines removed and the lines added in their place are compared as one text, so a word that only moved to another line, as when a paragraph is wrapped again, isn't marked. A word they share only by chance, between bigger changes, is marked with them, so what's left unmarked is what the change didn't touch. Lines with nothing in common but space have nothing marked, since nothing in them would stand out, and neither do more than 600 words of them, counting space and punctuation as words, which would take a noticeable moment to compare. *Unconfirmed.*
- **A diff's lines select as a file's do, and ⌘C copies what's selected, tabs and all.** Dragging selects, double-clicking selects a word and ⌘A selects every line shown, as `files/lines.md` says. Lines folded away aren't shown, so they aren't selected or copied. Copy in the Edit menu does what ⌘C does. They show no caret, as lines that can't be edited don't.
- **Side by side, what's selected keeps to its side,** so a copy is of one side's lines. Selecting on one side lets go of what was selected on the other.
- **Side by side, the two sides scroll as one, down and sideways, by the wheel over either.** They go as far sideways as the wider side's lines go, so a side whose lines are shorter goes on past their end with the other. The line numbers stay where they are as the code scrolls sideways. One scrollbar up and down, at the right, serves both.
- **⌘F opens the find bar over a diff, one bar over both sides,** with the keys and the count a file's has, as `files/lines.md` says. Matches are taken in the order they show in: down the lines, and on a row, the old side's before the new side's. Lines folded away aren't looked through, and once they're opened, they are.

  **Finding `pub` in a diff side by side: one bar over both sides, and the first match in view marked more strongly than the rest.** *Unconfirmed.*

  ![Finding in a diff](../screens/diff-finding.png)

- **The match shown stays the one it was as lines open above it, or as the diff is read again,** and the count takes in what's added.
- **Opening a fold, or adding a comment, leaves the line at the top of the view where it is, and what's selected selected.**
- **A fold is one line tall,** as the owner chose on 2026-12-06, so it takes no more room than a line of the code it stands for. Its arrows are in the line numbers' column, and how many lines it folds is where the code starts.
- **A comment, and the box a comment is written in, are as tall as what's in them, in whole lines,** and the box grows as its words wrap, from the frame they do. Side by side, each spans both sides. What's typed in the box never reaches the lines.
