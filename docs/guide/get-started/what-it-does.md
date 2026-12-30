# What Roundhouse does

Everything the app does today, on one page, with where to read more. What's designed and not built is on the [roadmap](../roadmap.md).

## Hand work over

- **One task, one workspace.** Each workspace has its own git worktree, branch, ten ports and chats. Chats in the same workspace share files. [Workspaces, projects and chats](../concepts/workspaces.md) says how they fit together.
- **Say what to work on as you make the workspace.** The agent starts at once, and a prompt sent while the workspace is still setting up waits, then sends. See [Hand a task to an agent](../guides/hand-a-task-to-an-agent.md).
- **Setup makes each worktree runnable.** It copies the ignored files a new worktree needs, such as `.env`, and runs the repository's setup script. See [Set up your repository](set-up-your-repository.md).
- **Agents can work together.** Ask one to start a workspace or chat, follow the work and answer questions along the way. See [Agents working together](../concepts/orchestration.md).
- **Agents work with full access, or plan first.** An agent doesn't stop to ask before each step. In plan mode it works out a plan, and asks before it changes anything. See [Full access and plan mode](../concepts/full-access-and-plan-mode.md).
- **One chat can [run commands on your other computers](../guides/computer-access.md).** You can approve one command or allow the chat to run more on that computer.
- **A prompt can carry files.** Paste a screenshot, or drop up to ten files on the composer.
- **Choose the model for each task.** On desktop, [choose a level or a specific model](../guides/choose-a-model.md) for a new workspace or your next prompt.
- **Titles are written for you.** Roundhouse names each workspace and chat from its first prompt. You can [let titles follow the work](../guides/keep-titles-up-to-date.md) or rename them yourself.

## Stay in the loop without watching

- **Every workspace has a mark.** A light sweeps it while the agent works, it turns red when the agent stopped short, and its colour is the pull request's. See [The status mark](../reference/the-status-mark.md).
- **A title turns bright when it needs a look.** That's a reply you haven't read, or an agent waiting on you. Arrows in the sidebar take you to unread replies out of view. See [Know when an agent needs you](../guides/know-when-an-agent-needs-you.md).
- **Notifications and a sound say so too,** when you're in another chat or another app.
- **Agents outlive the app.** A hub, a process outside the app, runs them. Quit the app and they keep working, and queued prompts still send. On a Mac, allow [background activity](../concepts/the-hub.md#background-activity-on-a-mac) first. See [The hub](../concepts/the-hub.md).
- **Performance Stats** shows how the app reaches your hub. [Check the hub connection](../guides/check-the-hub-connection.md) at the moment of a delay.
- **Your Mac stays awake while there's work,** and can sleep once agents are only waiting on you.
- **[The palette](../guides/search.md)** finds workspaces and commands. Search transcripts to find a message, even in archived work.
- **[Keyboard shortcuts](../reference/keys.md)** in Help lets you search by action or key and see where each shortcut works.
- **Home lists every workspace,** to find one, and to see where they all stand.

## Steer the work

- [Set a goal](../guides/set-a-goal.md) with `/goal` in a Codex chat. Codex keeps working across turns and reports when it reaches the goal.
- **Steer.** `Enter` while the agent works sends a prompt it reads at its next chance.
- **Queue.** `Cmd-Enter` holds a prompt for when the agent finishes. The hub keeps the queue, so it sends with the app closed.
- **Stop means stop.** Stopping the agent holds the queue until you say go. See [Steer or queue while it works](../guides/steer-or-queue.md).
- **Repeated tool calls can share one line.** Calls with individual descriptions stay visible. Open a group to [inspect the calls](../guides/inspect-repeated-calls.md) one at a time.
- **Answer in the chat.** You can send a message while you think about a question. See [Answer its questions](../guides/answer-its-questions.md).
- **Say a prompt or a written answer rather than type it,** by holding Space, heard by a model on your computer. See [Dictate a prompt](../guides/dictate-a-prompt.md).

## Review and merge

- **The changes sit beside the chat.** [Choose a base or review a range of stacked pull requests](../guides/review-its-changes.md#choose-what-to-compare). Click a file to review its changes in one column or side by side. [Switch to the file](../guides/inspect-an-edit.md) to edit it yourself.
- **Comment on lines of a file or its diff and have the agent read the comments.** See [Review its changes](../guides/review-its-changes.md).
- **A changed image is compared,** side by side, by flipping, or as what changed.
- **Every file in the workspace can be read,** ignored ones too, and a file's lines can be typed in, saved to the worktree as you leave them.
- **A bar says the first thing in the way of merging,** and offers the one thing to do about it, such as Push, Fix checks, Resolve or Merge. See [Take a pull request to merge](../guides/take-a-pull-request-to-merge.md).
- **Every row in the sidebar shows where its pull request stands.**
- **Agents push as the GitHub account you choose,** or the bot of a GitHub App, on the machines Roundhouse sets up GitHub on. On your own machine they push as you, unless you choose otherwise. See [Who agents are on GitHub](../concepts/who-agents-are-on-github.md).

## Keep long chats in hand

Context, limits, compacting and cache estimates depend on what the agent reports. Claude provides all of these. Antigravity reports context usage and plan limits alongside replies, thinking, tool calls, questions and plans. Codex chats show replies, available thinking summaries, tool calls, questions and plans, and report context usage and plan limits.

- **A ring shows how full the context is,** and bars beside it show what's left of your plan's limits. See [Watch context and limits](../guides/watch-context-and-limits.md).
- **Compact when you choose,** and say what to keep.
- **A chat says when its prompt cache is about to expire,** since the next prompt after that costs the most.
- **An outline lists a chat's prompts,** and `Cmd-F` finds text in all of it, however long. See [Finding, tabs and closing](../reference/chats/finding-tabs-and-closing.md).
- **A subagent's work opens in a separate tab,** so it doesn't bury the chat it's part of. Subagents are available in Claude Code and in Codex chats using the machine’s login. See [What a chat shows](../reference/chats/what-a-chat-shows.md#subagents).

## Around the edges

- **Updates never stop a running agent.** See [Updates](../reference/updates.md).
- **Nothing typed is lost.** What's in a composer, files and all, is kept until it's sent, and a prompt that can't send comes back to it.
- **[Add an MCP server to a project](../guides/add-a-project-mcp-server.md)** to give all its workspaces the same tools. [Search for a service or paste its URL](../guides/find-an-mcp-server.md). Each project can use a different account. The hub keeps each key or sign-in. [The plug in a chat](../reference/chats.md#the-chats-mcp-servers) shows the tools its agent has.
- **[Give agents access to AWS](../guides/give-agents-access-to-aws.md)** through an IAM role you choose for each project, with no static credentials.
- **Agents can use a browser,** once you turn it on: a Chrome on the hub's computer, for pages a fetch can't read, which they can click and type in. See [The browser](../concepts/the-browser.md).
- **A command line installs a hub as a service,** on a server with nobody logged in, and pairs devices with it. See [The command line](../reference/command-line.md).
- **A repository set up for Conductor works unchanged.** See [Coming from Conductor](coming-from-conductor.md).
- **Your agent, your login.** Roundhouse downloads the Claude, Codex or Antigravity CLI and uses your login. There's no Roundhouse account, and Roundhouse can't see your code or chats. See [Where data is kept](../reference/where-data-is-kept.md).
