# Archive and restore

A finished workspace doesn't need its worktree any more. Archiving puts it away, and keeps what matters.

## Archive a workspace

Any of these archives a workspace:

- **Point at its row** in the sidebar, and click the button at its right end. It works on any row, without opening the workspace.
- **Right-click its row,** and choose Archive.
- **Press `Cmd-Shift-A`, or choose File > Archive Workspace,** for the workspace showing. On Windows and Linux, a terminal has that key for Select All, as [Keys](../reference/keys.md#a-terminal) says, so archive from the File menu there.
- **Click `Archive` on its pull request's bar,** once the pull request is merged or closed.

![Pointing at a row shows the button that archives it](../../spec/screens/archive-button.png)

The row says `Archiving…` until it has gone. If it was the workspace showing, the window then shows the first one in the same project, or with none left there, the one at the top of the sidebar.

## What it keeps, and what goes

| | |
|---|---|
| **The branch** | Kept, wherever the agent left it |
| **The chats' history** | Kept, with the images in it |
| **The worktree** | Removed, with ignored files such as `.env` and `node_modules` |
| **Files attached to prompts, other than images** | Removed with the worktree |

The repository's `archive` script runs, if it has one, and then its agents stop.

## It won't lose your work

Archiving refuses if the worktree has uncommitted changes, or commits on no branch, and asks before it goes on. So committed work can't be lost, and uncommitted work can't be lost by accident. It asks too if the worktree has submodules, whose own commits would go with it, and if git can't read what's in it, as when its folder was deleted or moved by hand, since then nothing can say there's no work to lose.

Archiving either finishes or leaves the worktree as it was. If it can't move the worktree out of the way, as on Windows while a program has a file in it open, it says so and changes nothing.

## Find an archived workspace

Press `Cmd-K` and [search for the workspace](search.md) to read its chats while it stays archived. Choose **Only archived** to narrow the results.

Home includes archived workspaces by default. Choose **Only archived** to see just those workspaces, or **Showing all** at the top of the menu to see them alongside active ones.

![Every workspace, on Home](../../spec/screens/home.png)

## Bring one back

Choose **Restore workspace** under its chats, or click the archived workspace's row or button on Home. Roundhouse makes the worktree again from its branch, and runs setup again. The row says `Restoring…` meanwhile.

Its chats are as you left them, and the next prompt in one resumes the agent's conversation.

## From a terminal

```sh
roundhouse workspace archive euston
roundhouse workspace list --all
roundhouse workspace restore euston
```
