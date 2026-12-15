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
- **Find a decision.** "Find the chat where we discussed webhook retries and tell me why we chose three attempts."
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

An agent can follow another chat and keep working. Roundhouse tells it when the other agent ends a turn, needs an answer or runs into an error.

## Handling questions and proposals

A chat that an agent started asks questions and makes proposals as any chat does, and waits for an answer. You choose who answers: you, in that chat, or an agent that follows it, such as the one that started it, which can answer itself or bring it to you. Say which in your prompt.

## How it works

Roundhouse gives every agent the same set of tools through its built-in MCP server, `roundhouse`. Each agent can reach every workspace and chat on the same hub, including yours.

An agent can list workspaces and search chats across all projects or in a single project. A new workspace starts in the agent’s project unless you specify another.

```prompt
Find the chat in the website project that’s working on checkout. Ask it to try the new API in this workspace and follow the chat until you hear back.
```

An agent controls Roundhouse by calling tools. Each call returns a result directly to the agent. For example, the call to start a workspace returns a link as soon as Roundhouse starts creating it.

News arrives later as a prompt in the agent’s queue. That’s how the agent hears whether the new chat received its first prompt. Updates from chats it follows arrive the same way. If the agent has ended its turn, the news can start another one.

> [!NOTE]
> Reading changes in a workspace can wake the machine it’s on. If [archiving a workspace](../guides/archive-and-restore.md#it-wont-lose-your-work) could lose work, Roundhouse refuses. An agent [archiving its workspace](../guides/archive-and-restore.md#ask-the-agent-to-archive-its-workspace) can't override that check. For another workspace, agents are instructed to override it only with your permission.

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
Start three workspaces to make search faster, each with a different agent. When all three are done, compare their pull requests and tell me which you'd keep and why. Archive the others once I've chosen.
```

### A chat that keeps track

One agent follows chats across the project. It helps other agents get unstuck and brings you the decisions that need your attention.

```prompt
Keep track of this project's workspaces. When one's checks fail, tell its chat to fix them. When one is waiting on a decision, bring it to me with what you'd choose.
```
