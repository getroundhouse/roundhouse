# Review its changes

The Changes tab lists everything a workspace changes. Read the diff, comment on the lines you'd change, and send the comments back to the agent.

When your pull request merges into the workspace's base branch, **Changes** keeps showing the work you merged. Edit another file on the same branch and it joins the list. If you started the workspace from `main` and your stack merges into `main`, the list includes the lower pull requests as they merge too.

## On an iPhone or iPad

Tap **Changes** above the composer to see what the whole workspace changed against its base. That includes work you haven't committed and work from other chats. The row appears when there are changes.

- Tap a file to read its diff. To narrow the list, type part of a path in the filter. Tap a folder to fold it away. If only one file changed, it opens straight away.
- Read down one column. A minus sign marks a line that went away, and a plus sign marks a line that was added. A stronger tint marks the words that changed. Long lines wrap.
- Tap a count of unchanged lines for more context. The up and down arrows jump between edits in this file. The left and right arrows move between files.
- Tap **Changes** to go back to the list, or **Chat** to pick up the conversation. Open **Changes** again from the chat to return to your place.

![Reading a file's changes on an iPhone](../../spec/screens/phone/diff.png)

To comment on a line or browse **All files**, use the desktop app.

## See what changed

If Git can't read the workspace, **Changes** shows that the changes are unavailable. **All files** shows why it couldn't list the files. If the project folder moved, put it back in its original location.

The sidebar on the right lists every file the workspace changes against its base, with the lines each adds and removes. It switches to its Changes tab by itself the first time there's something to review. If the sidebar is hidden, press `Cmd-Shift-B` to open it.

![The sidebar of changes, with a comment waiting](../../spec/screens/changes.png)

The button beside the line totals shows the files as a list of paths or in folders.

## Choose what to compare

Click the base above the files to compare the workspace with another branch, tag or commit. Choose **Last commit** to see only uncommitted changes, including new files. Changing the comparison leaves your branch and files alone.

If your pull request belongs to a stack, the numbers beside the files show the stack in order, including merged and closed pull requests. You can review the stack even after every pull request has merged. Point to a number for its title.

1. Click a number to see that pull request's committed changes against the base GitHub reports for it.
2. To include more of the stack, click the base above the files and point to a lower pull request. The highlighted numbers show what you'll include. The stronger highlight marks the last pull request in the comparison.
3. Click to apply the range or press `Esc` to cancel. The pull request you pick as the base is excluded.

**Checkout** marks your current branch. Click that label to return to the workspace diff, including local edits. **All files** always shows your checkout. Return to **Changes** to resume the comparison.

## Read a diff

Click a file to see its diff in the workspace's file tab, the leftmost tab. Click another, and it takes the first one's place, so reviewing doesn't leave a tab for every file.

![A file's diff, with a comment on a changed line](../../spec/screens/diff.png)

- **Lines far from a change are folded** into a row that says how many there are. Its arrows show 20 more at a time.
- **The words that changed are marked more strongly** than the rest of their line, so a small edit to a long line stands out.
- **File and Diff** let you [switch between the current file and its changes](inspect-an-edit.md) when both are available.
- **The icons beside File and Diff** show changes in one column or side by side. The arrows show or collapse unchanged lines in either layout. For Markdown, click the eye to see the formatted document, with removed text struck through on red and added text on green.
- **A long line wraps onto the rows under it.** To scroll sideways to it, untick Wrap lines in the `…` menu at the right end of the bar, which covers every file and diff.
- **Select and copy lines as in an editor,** tabs and all. Side by side, what you select keeps to its side, and the two sides scroll as one.
- **`Cmd-F` finds in the lines shown,** in both sides at once side by side. Folded lines aren't found until you open them.

`Cmd-W` closes the file tab, and clicking a chat's tab goes back to the chat with the file still open behind it.

## Comment on a line

1. In **File** or **Diff**, hover a line and click its `+` button. To [comment on a block](comment-on-lines.md#comment-on-a-block), drag from the `+` to the other end of the block.
2. Write the comment and press `Enter`.

![Writing a comment on a changed line](../../spec/screens/writing-a-comment.png)

A comment stays where you wrote it. Open the **…** menu beside **Add to chat** to edit or delete it. The sidebar shows how many comments the file has.

## Give the comments to the agent

- **`Add to chat`,** on one comment, puts it in the composer after what's typed there, so you can say more with it.
- **Or ask the agent to read them,** such as "address my comments on this workspace’s files". The agent reads every comment with Roundhouse's tools, each with its file and line numbers.

A comment stays in the workspace until you delete it, so delete the ones the agent has dealt with.

## Compare a changed image

A changed image shows as Before and After, rather than as text. The bar above it chooses how:

- **Side by side.**
- **Before or After, one at a time.** Click the image or press Space to flip between them, and what changed jumps out.
- **Difference.** After, faded to grey, with every pixel that changed tinted yellow and each place outlined.

![What changed in an image, with the badge that moved outlined](../../spec/screens/image-difference.png)

## Read the code around a change

The sidebar's other tab, All files, lists every file in the worktree, ignored ones too. Click one to read it in the file tab, highlighted for its language, where `Cmd-F` finds in it. A file git ignores has a mark before its path there, which says **Ignored by Git** when you point at it. Type in it to change it, and it's saved to the worktree with `Cmd-S`, or as you leave it, as [Editing a file](../reference/the-diff.md#editing-a-file) says. An image opens as itself, and zooms and moves so a big one can be read, and a WebM video plays. A Markdown file shows rendered, with the images and videos it points to in the worktree and its Mermaid diagrams, and an SVG as its picture, each with a switch to its source.

[The diff](../reference/the-diff.md) has every rule.
