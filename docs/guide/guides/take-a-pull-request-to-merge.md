# Take a pull request to merge

A workspace's branch comes back as a pull request. Roundhouse says where it stands, and offers the one thing to do next, until it's merged.

It needs GitHub's CLI, `gh`, a GitHub account added in [Settings](../reference/settings.md#git) or `gh` logged in on the machine, and a repository with a GitHub remote. [Who agents are on GitHub](../concepts/who-agents-are-on-github.md) says which to choose.

## Open it

Press `Cmd-Shift-P`, or click `Create PR` at the top of the sidebar on the right.

That asks the agent to commit, push and run `gh pr create`. The agent knows why the changes were made, so it writes the better description.

## Read the bar

From then on, the top of the sidebar of changes is the pull request's bar. It has three things:

- **The pull request's number,** which opens it on GitHub.
- **The first thing in the way of merging it.**
- **The one thing to do about it,** as a button.

![Every state of the pull request's bar](../../spec/screens/pull-request-states.png)

An open pull request's bar is green, whatever's in the way. A red ✕ and red words say something has to be fixed first, a spinner that it's waiting on GitHub or someone else, and a check that it's ready to merge. A place in the merge queue is yellow, a draft grey, merged purple and closed red.

## Do the one thing

Each button asks the agent, in the chat showing, since the agent knows how the repository works: how it merges, and whether through a queue.

| The bar says | Its button |
|---|---|
| Uncommitted files | `Commit`, which pushes too |
| Commits to push | `Push` |
| Commits to pull | `Pull` |
| `Diverged from GitHub` | `Sync` |
| `Conflicts with main` | `Resolve` |
| `Changes requested` | `Address` |
| `Draft` | `Ready for review` |
| Checks failed | `Fix checks` |
| `Ready to merge` | `Merge` |

While it's waiting on GitHub or on someone else, such as checks running or a review, the bar offers nothing, since there's nothing for you to do. [Pull request states](../reference/pull-request-states.md) has the full order.

## Let the agent wait for you

An agent starts a follow when its next step depends on a pull request. You can keep talking to it meanwhile. You can also ask it to follow specific PR numbers until their required checks pass, all reported checks pass, or the PRs merge.

A follow includes open PRs lower in the same stack, so a conflict below your PR wakes the agent while CI is still running. The same follow tracks new pushes. Asking the agent to follow the same PRs again changes what the follow waits for.

**If you follow several PRs together**, the agent hears when one closes without merging. The follow keeps watching the others. If the closed PR reopens while the follow is active, it counts again. A push to a PR whose checks passed can also put it back in the running.

The follow ends when each PR you asked about has reached the goal or closed. The agent hears which PRs passed their checks, merged or closed without merging. A merge satisfies a follow for checks even if some checks failed. A lower PR only holds up the follow while an open PR you asked about depends on it, unless you asked to follow that lower PR too.

**A job can fail long before a required check reports the result.** For example, a required check might wait for every test to finish. When the agent waits for required checks or merging, Roundhouse warns it once per revision if a job fails or times out while required checks are pending.

The agent can investigate while other jobs run. A job marked “not directly required” can still cause a required check to fail. The agent hears separately if that happens. Once the merge queue takes the PR, Roundhouse waits for the queue’s decision before reporting failures.

When the chat [groups work in the background](../reference/chats/what-a-chat-shows.md#work-in-the-background), the follows share one line. It shows as many PR chips as fit, with failed checks first. Click a chip to open that PR. Click the count or a number such as `+3` to see each follow and its `Stop` button.

![Nine follows on one line at the end of the chat](../../spec/screens/following-several.png)

A follow for checks counts the ones it waits for, such as `2 required checks running`, which can be fewer than the bar counts, since the bar counts every check. A follow for merging says what the bar would say of the pull request holding it, such as `Running checks in the queue`.

Click **Stop** on one follow and Roundhouse tells the agent which follow you stopped. The others continue. Stopping the agent, closing the chat or archiving the workspace ends all its follows without sending it another prompt.

![Independent waits on a stack's required checks and another PR's merge, which is in the merge queue](../../spec/screens/waiting-on-stacks.png)

The hub keeps the follows, and reads their pull requests from GitHub itself, using [the project’s GitHub account](../concepts/who-agents-are-on-github.md), so they go on with the app closed, and through an update. Follows on the same account are read together, so many cost little of GitHub's hourly limit, and with the workspace's own pull request, so a follow of it and the bar always agree. Only repositories on github.com can be read, so not those on GitHub Enterprise Server or on a `ghe.com` host. You can ask for a time limit.

If GitHub temporarily cannot be read, the follow keeps its last observation and says what failed.

## Watch them all

Every workspace's mark takes its pull request's colour, so the sidebar shows where each one stands without opening it: green for open, yellow in the merge queue, purple once merged.

Roundhouse reads each pull request again on its own, and stays within what GitHub's hourly limit can spare, since your agents' own `gh` shares it.

## Finish

Once the pull request is merged or closed, the bar offers `Archive`. You can also [ask the agent to archive its workspace](archive-and-restore.md#ask-the-agent-to-archive-its-workspace) when the pull request merges.
