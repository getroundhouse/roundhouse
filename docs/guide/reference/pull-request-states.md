# Pull request states

What the pull request's bar says in each state, and what it offers. [Take a pull request to merge](../guides/take-a-pull-request-to-merge.md) is the walk-through.

![Every state of the pull request's bar](../../spec/screens/pull-request-states.png)

## The first thing in the way

The bar says one thing: the first that's true, in this order.

| The bar says | What it means | Its button |
|---|---|---|
| `Merged` or `Closed` | Nothing else matters now | `Archive` |
| `Queued to merge`, `Running checks in the queue`, `Merge queue locked` | It's in the merge queue, which merges it whatever else is true | |
| `Failed in the merge queue` | It can't merge, and is leaving the queue | |
| `3 uncommitted files` | Work in the worktree that isn't committed | `Commit`, which pushes too |
| `Diverged from GitHub` | The branch and GitHub each have commits the other doesn't | `Sync` |
| `2 commits to pull` | GitHub has commits the worktree doesn't | `Pull` |
| `2 commits to push` | The worktree has commits GitHub doesn't | `Push` |
| `Conflicts with main` | It conflicts with its base | `Resolve` |
| `Changes requested` | A reviewer asked for changes | `Address` |
| `Draft` | It's still a draft | `Ready for review` |
| `Reading its checks` | It's been found, as a chip in a chat finds one, and its checks haven't been read yet | |
| `2 checks failed` | Checks failed | `Fix checks` |
| `2 checks running` | Checks are still running | |
| `Review required` | It's waiting on a review | |
| `Blocked from merging` | One of the repository's other rules is in the way | |
| `Checking whether it can merge` | GitHub is still working it out | |
| `Ready to merge` | Nothing is in the way | `Merge` |

What's in the worktree comes before what GitHub says, because GitHub's answers are about an older commit until it's pushed.

A workspace with no pull request says `No pull request`, and offers `Create PR`. One whose repository GitHub doesn't show the project’s account says `Can't see its pull request`, and offers `Open Settings`, as [Troubleshooting](../help/troubleshooting.md#the-pull-requests-bar-says-it-cant-see-the-pull-request) says.

Wherever GitHub says something this version doesn't know, the bar says `See it on GitHub` and offers nothing, rather than guess.

## What a button does

Each button asks the agent, in the chat showing, and shows that chat. The agent knows why the changes were made and how the repository works, such as how it merges.

`Archive` is the one that doesn't: it archives the workspace.

Where the bar offers nothing, it's waiting on GitHub or on someone else.

## Colours

| Colour | Where it stands |
|---|---|
| Green | Open, whatever's in the way |
| Yellow | In the merge queue |
| Purple | Merged |
| Muted red | Closed |
| Grey | A draft, whatever's in the way, such as conflicts |

The colour says what the pull request is, and the words say what's in the way, so a draft that conflicts is grey and says `Conflicts with main`. The workspace's mark in the sidebar takes the same colours, and so does a pull request's chip in a chat.

Before the words, a sign says what kind of thing is in the way:

| Sign | What it means |
|---|---|
| A red ✕, with the words in red | Something has to be fixed before it can merge: conflicts, changes requested or failed checks |
| A spinner | It's waiting on GitHub or someone else, such as checks running or a review |
| A check | Nothing is in the way |

Work in the worktree, such as uncommitted files, has no sign, since its button says what to do.

## While the sidebar is hidden

When there's room, the workspace's header shows the pull request's number, sign and button. If the window is too narrow, press `Cmd-Shift-B` to see them in the sidebar of changes.

## When it's read

The hub uses the project’s [GitHub account](settings.md#git) to read the pull request, then sends the result to every app showing it.

- Each time its workspace is shown, and every 30 seconds while it shows.
- When a turn ends.
- When the worktree checks out another branch, or pushes.
- On its own, for every workspace, so each row in the sidebar is up to date.

- **When you show a workspace, the hub can reuse a reading from the last 10 seconds.** A push or the end of a turn triggers a fresh check even if the hub just read the pull request.
- **Each check counts once, as its latest run,** so a rerun that passed reads as passed. When a push starts a workflow again on a commit it's already running on, as pushing a stack's branches does, the run GitHub cancels doesn't count, so the checks read as running until the other run reports them.
- **The hub saves part of GitHub's hourly limit for you and other tools such as `gh`.** When GitHub reports only the last fifth left, the hub pauses automatic checks, including those after a turn, and declines requests from agents. Opening a workspace can still refresh its pull request.
- **What was found is kept across restarts,** and GitHub failing, such as while offline, never takes away a pull request already found. If the hub's copy of what GitHub said is emptied, as an update can, the workspace keeps its pull request, and the bar says it's looking until it's read again.
- **A workspace's pull request is the one from the branch its branch is pushed to on GitHub.** Two workspaces on the same branch show the same one. A merged or closed one from an earlier branch that had the same name doesn't show, unless the workspace had it.

Until the branch is pushed, with its upstream set to a branch of the same name, as `git push -u origin HEAD` does, or without a GitHub login to read it as, or a repository on github.com, there's no pull request to read, and the bar offers to create one.
