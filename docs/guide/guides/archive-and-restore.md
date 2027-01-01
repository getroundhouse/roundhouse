# Archive and restore

A finished workspace doesn't need its worktree any more. Archiving puts it away, and keeps what matters.

You can also [archive a whole project](archive-a-project.md). To [delete a workspace permanently](archive-a-project.md#delete-permanently), archive it first.

## Archive a workspace

Any of these archives a workspace:

- **Point at its row** in the sidebar, and click the button at its right end. It works on any row, without opening the workspace.
- **Right-click its row,** and choose Archive.
- **Press `Cmd-Shift-A`, or choose File > Archive Workspace,** for the workspace showing. On Windows and Linux, a terminal has that key for Select All, as [Keys](../reference/keys.md#a-terminal) says, so archive from the File menu there.
- **Click `Archive` on its pull request's bar,** once the pull request is merged or closed.

![Pointing at a row shows the button that archives it](../../spec/screens/archive-button.png)

If a chat is working, waiting for approval, running something in the background or following something, Roundhouse asks before stopping it. Choose **Keep working** to leave it running. **Archive anyway** cancels unfinished turns and stops background work. Completed turns keep their results.

On Windows, Roundhouse closes the workspace's terminals before it moves the folder. If another program blocks the move, the workspace stays open and you can start a new terminal.

The row says `Archiving…` until it has gone. If it was the workspace showing, the window then shows the first one in the same project, or with none left there, the one at the top of the sidebar.

If the archive fails, closing the notice leaves a warning on the workspace's row in the sidebar. Choose the warning to see why without switching chats. Choose **Try again** to repeat the usual checks or **Dismiss** to clear the warning.

## Ask the agent to archive its workspace

```prompt
Archive this workspace when the pull request merges.
```

The agent can [follow the pull request](take-a-pull-request-to-merge.md#let-the-agent-wait-for-you) until it merges, then ask Roundhouse to archive the workspace. Roundhouse saves the agent's final reply first.

If you change your mind, ask the agent to cancel the archive before its turn ends. Sending or queuing a prompt leaves the request in place. Stopping the turn, a failure or an interruption clears it.

If another chat is working, a terminal is open, work is pending or archiving would lose changes, the workspace stays open. The chat tells you why. The agent can't force the archive.

## What it keeps, and what goes

| | |
|---|---|
| **The branch** | Kept, wherever the agent left it |
| **The chats' history** | Kept, with the images in it |
| **The worktree** | Removed, with ignored files such as `.env` and `node_modules` |
| **Temporary files** | Left for the system to clear, since other programs share its temporary folder |
| **Files attached to prompts, other than images** | Removed with the worktree |

Roundhouse stops the workspace's agents, then runs the repository's `archive` script, if it has one. If the script fails, the workspace stays open with its agents stopped, unless you choose **Archive anyway**.

On a temporary machine, Roundhouse saves unpushed commits before giving up the machine. If the backup is too large and you choose to discard work, those commits can be lost. Push them first to keep them.

## When Roundhouse asks before archiving

Archiving refuses if the worktree has uncommitted changes, or commits on no branch, and asks before it goes on. It asks too if the worktree has submodules, whose own commits would go with it, and if git can't read what's in it, as when its folder was deleted or moved by hand, since then nothing can say there's no work to lose.

Archiving either finishes or leaves the worktree as it was. If it can't move the worktree out of the way, as on Windows while a program has a file in it open, it says so and changes nothing.

## If the project folder moved

Put the original checkout back where it was. If you can't, copy the workspace files you want to keep somewhere safe before archiving. Choosing **Archive anyway** deletes the remaining files. Both committed and uncommitted work may be unrecoverable.

While the checkout is missing, Roundhouse skips the archive script. An empty or missing workspace folder needs no confirmation for files. An empty folder Git has already forgotten can also be archived. To restore the workspace later, you need the checkout and its branch.

## Find an archived workspace

If you just archived the workspace you were in, press `Cmd-K` and then Enter to read its chats. It stays archived.

To find another archived workspace, press `Cmd-K` and [search for it](search.md). Choose **Only archived** to narrow the results.

Home includes archived workspaces by default. Click an archived workspace’s row to read its chats. The workspace stays archived. Choose **Only archived** to see just those workspaces, or **Showing all** at the top of the menu to see them alongside active ones.

![Every workspace, on Home](../../spec/screens/home.png)

## Bring one back

Choose **Restore workspace** under its chats, or click **Restore** at the end of its row on Home. Roundhouse makes the worktree again from its branch and runs setup again. The row says `Restoring…` meanwhile.

When Roundhouse recreates a local branch on a temporary machine, it remembers which branch on `origin` it tracked. That lets Roundhouse find the pull request and its stack even if GitHub deleted the remote branch after the merge.

Your chats keep their transcripts. Your next prompt resumes the agent's conversation. If the [saved conversation is missing](../reference/chats/finding-tabs-and-closing.md#if-the-saved-conversation-is-missing), the agent starts a new one with recent chat history.
