# Review a range of lines

On desktop, follow a link to a block of code or leave one comment on several lines of a file or its diff. Saving keeps the comment in the workspace. You decide when to share it with the agent.

## Follow a link

A link such as `src/model.rs:23-27` opens the file with lines 23 through 27 highlighted. The first line sits near the top when there’s room below it. You can scroll away and back without losing the mark.

Press `Escape`, click in the code or move the caret to clear the highlight. If Find is open, `Escape` closes it first. Dragging across the text selects it for copying.

## Comment on a block

1. Open a workspace file from **All files**, a link in chat or **Changes**. If you see a preview, choose **Source**. Point at the first or last line you want to discuss.
2. Drag up or down from the `+` beside the line number. That `+` stays where you started. A second `+` follows the pointer. A copper bar connects them beside the line numbers. Press `Escape` to cancel the drag.
3. Release to open the comment box below the block. Check the line numbers, write your comment and press `Enter` to save it.

Saving clears the bar and leaves the line numbers beside the comment. To bring the bar back, open the **…** menu beside **Add to chat** and choose **Edit**.

Click the `+` for a single line. You can comment even if the file hasn’t changed. **All files** shows the comment count beside the file or its closed folder.

**File** and **Diff** share comments on the current lines. A comment on removed lines alone stays in the diff. A comment keeps its line numbers, so check the code if the file changes.

In a diff, click the arrows to expand folded lines before you drag.

In one column, you can drag across a replacement to comment on what changed. The comment shows both ranges, such as **Removed 23–25 · Added 23–27**. Side by side, the range stays in the column where you started. The comment sits below that column when it fits. It spans both columns if space is tight or the range covers both versions.

## Give the comment to the agent

**Add to chat** puts the comment and its location after anything you’ve typed in the composer. You can add more comments before you send the message. A comment on removed lines names the lines in the old version.

You can also [ask the agent to read all your comments](review-its-changes.md#give-the-comments-to-the-agent). Editing a comment keeps the same range.
