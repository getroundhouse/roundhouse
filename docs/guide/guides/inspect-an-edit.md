# Inspect an edit

See what an agent changed in one step, then review all the changes to that file or edit it yourself.

## Stay in the chat

On desktop, rest the pointer on an edit or its filename. **This edit** shows what changed in that call. If the edit is long, move the pointer onto the preview and scroll through it. The filename and number of changes stay in view. Move away to dismiss the preview.

Click **Edit** or the arrow beside it to keep the changes open in the chat. You can compare two edits in the conversation, find a line with `Cmd-F` or select and copy code. Click **Copy added lines** to copy the new code without line numbers or diff marks. If the agent changed several files together, open the row and click the filename you want to review.

![An edit preview above the filename](../../spec/screens/tool-file-chip-hovered.png)

## Review what’s in the workspace

Click the filename on an edit to open the same diff you’d see from **Changes**. Roundhouse takes you to the change if it can still find it. If there’s no change left to show, as when the file is back to its original contents, the file opens at the edited line instead. A Markdown file opens rendered. Git keeps no diff of a file it ignores, so it opens this way too, with a mark before its path that says **Ignored by Git** when you point at it.

For example, an agent raises a timeout from 10 seconds to 20, then to 30. Open the first row to see 10 become 20. Click its filename to see 10 become 30.

A write or deletion also opens the workspace diff. A move opens it under the new name. If a call failed, open the row to see what the agent tried. The filename opens the current file if it’s available.

A filename on a read, a search result or a link in a reply opens the current file. A [link to one or more lines](../reference/chats/what-a-chat-shows.md#links-to-files) highlights them in the source.

If the filename points outside the worktree, it opens the [current file on the workspace's machine](../reference/the-diff.md#editing-a-file). It opens read-only, even on an edit. Choose **Edit file** to make changes. They won't appear in the workspace diff.

## Switch between the file and its diff

Use **File** and **Diff** in the same tab to move between the code and its changes without losing your place. The switch appears only when both views are available. An unchanged file opens directly in the editor. A deleted file opens directly in its diff.

- Choose **File** to read or edit the current file. Switching to **Diff** saves what you typed. If the save fails, the file stays open so you can resolve it.
- Choose **Diff** to review changes against the workspace’s base and leave comments. Use the icons above the diff to see changes in one column or side by side. In either layout, click the arrows to show all unchanged lines. Click again to collapse them. For Markdown, click the eye to review changes in the formatted document.

![The workspace diff shown side by side, with File and Diff at the right](../../spec/screens/diff-split.png)

Click the chat’s tab to return to the conversation. Your open edits stay open.
