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

- **A new workspace** has a separate worktree and branch. Use one when the change needs a separate pull request or when agents would otherwise edit the same files.
- **A chat in the same workspace** shares its files and branch. It's for work on the same change: a review, a second opinion from another model, something to look into, or the next step once this one is done.
- **A subagent** works inside the turn of the agent that started it. Claude Code and Codex on the machine’s login can use one for a quick search. With a [connected ChatGPT plan](../guides/connect-codex.md), ask Codex to start another chat.

> [!TIP]
> Unlike a subagent, a chat an agent starts can be with [any agent supported by Roundhouse](../reference/chats/models-and-plan-mode.md#choose-the-agent), such as Codex reviewing what Claude wrote. It can also run on [another of your accounts](../reference/settings.md#put-chats-on-accounts-automatically), so a big job spreads across your subscriptions.

## Choose where a workspace starts

An agent can start a workspace from a branch or commit. For the repository’s default branch, it leaves out `base` when it calls `start_workspace`.

If the default branch is `main` and the agent asks for `main` by name, a managed clone uses `origin/main`. A project linked to your own checkout uses your local `main`, including commits you haven’t pushed. You can ask for `origin/main` or `refs/heads/main` to choose the remote or local branch explicitly.

## Name delegated work

When an agent starts several chats, it can give each one a short title that distinguishes its assignment, such as “Security review” or “Migration tests”. The optional `initial_title` on `start_chat` names the new chat. On `start_workspace` it names both the workspace and its first chat.

If the agent leaves out the title, Roundhouse generates one from the first prompt. Either way, [automatic updates](../guides/keep-titles-up-to-date.md) can follow the work. If you ask the agent to rename an existing chat or workspace, the title stays as you set it.

## Choose a model for delegated work

You can give the same [level](../guides/choose-a-model.md#choose-by-level) to several agents while keeping your own chat on another model.

```prompt
Start three workspaces in parallel at level 3. Give one the importer, one the exporter and one the migration. Follow all three.
```

An agent can pass a level directly to `start_workspace` or `start_chat`. Each start takes the first available choice at that level on the destination machine. If none is available, Roundhouse tells the agent so it can choose again. When the agent leaves the choice to Roundhouse, both tools use your starting level for new workspaces, initially 4.

The agent can use `get_model_scale` to see the order and preview each level. To request a specific combination of agent, model, effort and speed, it can copy a `selection_id` from the scale or from `get_model_catalog`. The catalog also includes models outside your scale. To keep a specific version, ask the agent to choose that version in the catalog.

With a level, the agent can request a speed or leave it at your usual speed for the model. If the requested speed is unavailable, Roundhouse uses an available speed and keeps the model and effort.

## Waiting on other agents

An agent can follow another chat and keep working. Roundhouse tells it when the other agent ends a turn, needs an answer or runs into an error.

## Handling questions and proposals

Tell your agent which questions and proposals to answer in other chats and which to bring to you.

## How it works

Agents share a set of tools through Roundhouse’s built-in MCP server, `roundhouse`. Each agent can reach every workspace and chat on the same hub, including yours.

An agent can list workspaces and search chats across all projects or in a single project. A new workspace starts in the agent’s project unless you specify another.

```prompt
Find the chat in the website project that’s working on checkout. Ask it to try the new API in this workspace and follow the chat until you hear back.
```

An agent controls Roundhouse by calling tools. Each call returns a result directly to the agent. For example, the call to start a workspace returns a link as soon as Roundhouse starts creating it.

News arrives later as a prompt, ahead of anything in the agent’s queue. That’s how the agent hears whether the new chat received its first prompt. Updates from chats it follows arrive the same way. If the agent has ended its turn, the news can start another one.

> [!NOTE]
> Reading changes in a workspace can wake the machine it’s on. If [archiving a workspace](../guides/archive-and-restore.md#when-roundhouse-asks-before-archiving) could lose work, Roundhouse refuses. An agent [archiving its workspace](../guides/archive-and-restore.md#ask-the-agent-to-archive-its-workspace) can't override that check. For another workspace, agents are instructed to override it only with your permission.

## Example workflows

A workflow is how agents are arranged for a job: who does what, who talks to whom, and who answers questions. None is built in, and each of these suits many tasks.

### A swarm with a lead

One chat splits the job, and gives each part to a workspace whose first prompt says what it owns, what it mustn't touch, and what done means. The lead reviews each pull request, or has another chat review it, and brings the results together. It suits a change that splits into parts that don't touch the same files.

```prompt
Plan how to move the four parsers to the new error type, and check the plan with me. Then start a workspace for each parser, saying what it owns and what done means. Have Codex review each pull request, and tell me when all four are ready.
```

Agents that work for hours can drift: each answer is reasonable on its own, but the work ends somewhere you never chose. So have the lead answer what's within the task, and bring you anything that changes what the software does.

### An author and a reviewer

Ask the author for an independent review. Roundhouse guides it to start a fresh chat in the same workspace, so the reviewer can see uncommitted changes and new files. You can name a different agent or model.

If your project has a review guide, link to it in the project’s instructions. Roundhouse tells the author to read it and give each reviewer its path. Reviewers check the project’s instructions themselves if their assignment leaves out the guide.

```prompt
Start a chat with Codex in this workspace to review what you changed. Fix what it finds that's real, tell it why for what isn't, and go on until it has nothing left.
```

### Trying it several ways

Give several workspaces the same task, each with a different model or approach. Then you, or the chat that started them, compare the results and keep the best. It suits a task with no clear best approach, such as a stubborn bug or a new screen.

```prompt
Start three workspaces to make search faster, each with a different agent. When all three are done, compare their pull requests and tell me which you'd keep and why. Archive the others once I've chosen.
```

### A chat that keeps track

One agent follows chats across the project. It helps other agents get unstuck and brings you the decisions that need your attention.

```prompt
Keep track of this project's workspaces. When one's checks fail, tell its chat to fix them. When one is waiting on a decision, bring it to me with what you'd choose.
```
