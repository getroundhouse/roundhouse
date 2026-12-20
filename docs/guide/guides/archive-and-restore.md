# Archive and restore

A finished workspace doesn't need its worktree any more. Archiving puts it away, and keeps what matters.

## Archive a workspace

Any of these archives a workspace:

- **Point at its row** in the sidebar, and click the button at its right end. It works on any row, without opening the workspace.
- **Right-click its row,** and choose Archive.
- **Press `Cmd-Shift-A`, or choose File > Archive Workspace,** for the workspace showing. On Windows and Linux, a terminal has that key for Select All, as [Keys](../reference/keys.md#a-terminal) says, so archive from the File menu there.
- **Click `Archive` on its pull request's bar,** once the pull request is merged or closed.

![Pointing at a row shows the button that archives it](../../spec/screens/archive-button.png)

The row says `Archiving…` until it has gone.

## What it keeps, and what goes

| | |
|---|---|
| **The branch** | Kept, wherever the agent left it |
| **The chats' history** | Kept, with the images in it |
| **The worktree** | Removed, with ignored files such as `.env` and `node_modules` |
| **Files attached to prompts, other than images** | Removed with the worktree |

The repository's `archive` script runs, if it has one, and then its agents stop.

## When Roundhouse asks before archiving

Archiving refuses if the worktree has uncommitted changes, or commits on no branch, and asks before it goes on. It asks too if the worktree has submodules, whose own commits would go with it, and if git can't read what's in it, as when its folder was deleted or moved by hand, since then nothing can say there's no work to lose.

Archiving either finishes or leaves the worktree as it was. If it can't move the worktree out of the way, as on Windows while a program has a file in it open, it says so and changes nothing.

## If the project folder moved

On the hub's machine, right-click the project name in the sidebar, choose **Reconnect project…** and select the original checkout in its new location. Roundhouse repairs the links to its worktrees. Your workspaces and chats stay together. A fresh clone may lack the local branches and worktree records.

While the checkout is missing, Roundhouse skips the archive script. It can archive a workspace whose folder is empty or gone. If files remain, **Archive anyway** deletes them. Both committed and uncommitted work may be unrecoverable. To restore an archived workspace, reconnect the checkout that holds its branch first.

## Find an archived workspace

Home, at the top of the sidebar, is the only place archived workspaces are listed. Its bar can hide archived workspaces, show them too, or show only them.

![Every workspace, on Home](../../spec/screens/home.png)

## Bring one back

Click an archived workspace's row on Home, or its button. Roundhouse makes the worktree again from its branch, and runs setup again. The row says `Restoring…` meanwhile.

Its chats are as you left them, and the next prompt in one resumes the agent's conversation.

## From a terminal

```sh
roundhouse workspace archive euston
roundhouse workspace list --all
roundhouse workspace restore euston
```
