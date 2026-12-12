---
published: false
---

# Agents working together

Agents can use Roundhouse as you do: start workspaces and chats, follow how they're doing, and send them prompts. That lets them work together however suits the job, splitting it up, working in parallel, and reviewing each other's work.

## Use cases

- **Delegate.** "Start a workspace to add retries to the webhook client, and tell me when its pull request is ready."
- **Work in parallel.** "Fix each of these five flaky tests in a separate workspace."
- **Get a review.** "Start a chat with Codex in this workspace to review what you changed, and fix what it finds."
- **Follow up.** "Check on the login workspace, and if its checks fail, tell its chat what to fix."
- **Keep track.** "Look over this project's workspaces, and tell me which are waiting on me and which have failing checks."

## Workspaces and chats

An agent can hand out work in three ways, and which it picks decides what the work shares:

- **A new workspace** has its own worktree and branch, and ends as its own pull request. It's for work that should land on its own, or that changes files while other agents change theirs.
- **A chat in the same workspace** shares its files and branch. It's for work on the same change: a review, a second opinion from another model, something to look into, or the next step once this one is done.
- **A subagent** works inside the turn of the agent that started it. It's for a quick search, or a read that reports back.

Work that needs a separate checkout is always a workspace, so you can see its chat, its diff and its pull request. Agents don't make other worktrees: Roundhouse refuses a Claude subagent that would start in a separate worktree, and tells Claude to start a workspace instead.

> [!TIP]
> Unlike a subagent, a chat an agent starts can be with [any agent supported by Roundhouse](../reference/chats/models-and-plan-mode.md#choose-the-agent), such as Codex reviewing what Claude wrote. It can also run on [another of your accounts](../reference/settings.md#put-chats-on-accounts-automatically), so a big job spreads across your subscriptions.

## Waiting on other agents

An agent doesn't keep checking on the agents it's waiting for. It follows their chats, for one turn or until it stops following, and hears when one finishes, needs an answer or fails, free to go on with other work meanwhile. With nothing left to do, it ends its turn, and the next thing it hears starts another.

It follows pull requests the same way, until their required checks pass or they merge, as it chooses. It hears each thing that happens once, in its chat, such as a check that fails, a conflict or a review asking for changes, and the follow goes on past it. So an agent can fix a failed check, or leave it to you, and still hear when the checks pass.

You can stop a follow yourself, in the chat that's following.

Starting a chat doesn't follow it, so an agent chooses each time: it follows a workspace it hands work to, and leaves one it started for you to take over.

## Handling questions and proposals

A chat that an agent started asks questions and makes proposals as any chat does, and waits for an answer. You choose who answers: you, in that chat, or an agent that follows it, such as the one that started it, which can answer itself or bring it to you. Say which in your prompt.

Only you can approve a chat's plan, or let it run a command, reach the network or a file, or answer a tool server. When a chat waits for you like this, an agent that follows it is told so, and what for, so it can bring it to you.

## How it works

Agents have Roundhouse's tools, in its MCP server, `roundhouse`, which control Roundhouse much as you do from the app. In its project, an agent can:

- start a workspace, with its first prompt, and the agent, model and effort its chat runs with;
- start a chat in any workspace;
- list workspaces and chats, such as those working, those waiting on someone, or those it started;
- read a chat's replies;
- follow a chat, for one turn or until it stops following, to hear when it finishes, needs an answer or fails;
- follow pull requests, until their required checks pass or they merge, to hear each check that fails, each conflict and each review asking for changes;
- send a chat a prompt, which steers its agent or waits in its queue, as one of yours does;
- answer a chat's question or proposal;
- stop a chat's turn, close a chat, or archive a workspace.

It reaches every workspace and chat in its project, yours included, and none in other projects. Claude, Codex and Antigravity can all use the tools, and start chats with any of the three.

[Archiving refuses](../guides/archive-and-restore.md#it-wont-lose-your-work) when work would be lost, as it does for you. An agent can go on past that, as you can, but it's told to only when you've said so.

## Example workflows

A workflow is how agents are arranged for a job: who does what, who talks to whom, and who answers questions. None is built in, and each of these suits many tasks.

### A swarm with a lead

One chat splits the job, and gives each part to a workspace whose first prompt says what it owns, what it mustn't touch, and what done means. The lead reviews each pull request, or has another chat review it, and brings the results together. It suits a change that splits into parts that don't touch the same files.

```prompt
Plan how to move the four parsers to the new error type, and check the plan with me. Then start a workspace for each parser, saying what it owns and what done means. Have Codex review each pull request, and tell me when all four are ready.
```

Agents that work for hours can drift: each answer is reasonable on its own, but the work ends somewhere you never chose. So have the lead answer what's within the task, and bring you anything that changes what the software does.

### An author and a reviewer

One chat writes, and another, on a different model, reviews. The reviewer sends what it finds to the author's chat, and they go back and forth until the review is clean. Neither leads.

```prompt
Start a chat with Codex in this workspace to review what you changed. Fix what it finds that's real, tell it why for what isn't, and go on until it has nothing left.
```

### Trying it several ways

Several workspaces take the same task, each on a different model or with a different approach, and none sees the others' work. Then you, or the chat that started them, compare the results and keep the best. It suits a task with no clear best approach, such as a stubborn bug or a new screen.

```prompt
Start three workspaces to make search faster, one each with Claude, Codex and Antigravity. When all three are done, compare their pull requests and tell me which you'd keep and why. Archive the others once I've chosen.
```

### A chat that keeps track

One chat looks after the project as a whole, rather than any one change. It follows every workspace, gets the ones that are stuck moving again, and brings you only what needs you, so you don't have to check each one.

```prompt
Keep track of this project's workspaces. When one's checks fail, tell its chat to fix them. When one is waiting on a decision, bring it to me with what you'd choose.
```
