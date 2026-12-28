# Models and plan mode

Which model a chat runs, how hard it thinks, and whether it asks before changing anything.

## Choose the agent

The new-workspace dialog and model picker show only agents configured for the workspace's provider, with either a connected account or a sign-in on that machine. In an existing workspace, the `+` beside the chat tabs offers a new chat for each configured agent. On desktop, click the model name below your draft to [choose who answers next](../../guides/switch-agents.md), even while the current agent works.

On an iPhone or iPad, tapping a repository in **New workspace** asks which agent to start with when more than one agent is configured for that provider. In a chat, tap the workspace's name at the top for a new chat with each configured agent.

You can pick a model and effort before creating your first workspace for any configured agent. If a Codex chat uses a [connected ChatGPT plan](../../guides/connect-codex.md), the hub asks OpenAI directly and shows your choices before a sandbox starts. Otherwise, the hub asks the agent’s CLI through preflight.

All projects and workspaces using the same connected account share its list. With a machine’s sign-in, each local or shared provider gets its own list. Blank per-workspace sandboxes have no machine sign-in, so only agents with a connected account are available there.

The hub checks each provider when it connects or an account changes, and refreshes lists every hour. While checking after a restart, Roundhouse shows any saved list. If a refresh fails, you can keep choosing from the saved list while the hub backs off and tries again. If there’s no list to show, choose **Retry**.

## The model and its effort

On desktop, [choose a level or a specific model](../../guides/choose-a-model.md). The composer shows the model, its effort if available and any speed other than Standard.

![The model picker in a chat](../../../spec/screens/model-picker.png)

| | Choices |
|---|---|
| **Claude models** | The models your Claude Code CLI and account offer. On Claude Pro, Fable shows once you [turn on models that need usage credits](../settings.md#agents) |
| **Codex models** | The models your ChatGPT plan or Codex CLI offers |
| **Antigravity models** | The models your Antigravity sign-in offers (Google account or Gemini API key) |
| **Effort** | How hard the model thinks, where the model offers a choice |
| **Speed** | Standard and any other speeds offered for this model and account |

- **A new desktop workspace uses your [starting level](../../guides/customize-model-levels.md).** Roundhouse checks the selected provider’s model lists and connected accounts. The recommended scale starts at level 4 and tries Astra High, Opus High and Neon High in that order. If none is available, choose a model before creating the workspace. Your draft stays in place.
- **Unconfigured agents are hidden until you sign in.** Connect an account in **Settings → Agents**, or sign in to the agent's CLI on the hub machine, to make it available.
- **Each level has an order.** Click a number to select the first available choice. Click it again to check availability again. Choosing an alternative in **Levels** leaves the order alone.
- **Claude Code can choose the version.** For example, **Opus** follows Claude Code’s configuration. **Opus 5.6** stays on that version. The version it reports can differ between accounts and change while a prompt waits in the queue.
- **The picker shows your choice for the next prompt.** Roundhouse saves it with the chat across devices. Changing it leaves the current turn, automatic follow-ups and earlier prompts alone.
- **Each prompt keeps its agent, model, effort and requested speed.** Claude Code can change effort when you [steer](../../guides/steer-or-queue.md#steer). For other changes during a turn, [queue the prompt](../../guides/steer-or-queue.md#queue).
- **A new chat with the selected agent keeps the model and effort shown in the picker.** A new chat with another agent starts on that agent’s defaults.
- **For Claude, sending a prompt to another model writes the conversation to the prompt cache again,** and the picker says how much before you switch. See [Context, compacting and the cache](context-compacting-and-the-cache.md).

## Approval modes

A chat is in one of two:

| Mode | What the agent does |
|---|---|
| **Full access** | Uses any tool without asking, but for the few things its own CLI asks about in any mode, which a setting can allow for you. A chat starts here, unless plan mode was on in the new-workspace dialog |
| **Plan mode** | Works out a plan, and asks before changing anything |

[Full access and plan mode](../../concepts/full-access-and-plan-mode.md) says why full access is where a chat starts.

## Plan mode

- **`Shift-Tab` in the composer turns it on and off immediately,** and so does `Plan mode` in the menu the composer's `+` opens. The new-workspace dialog has both too.
- **The composer shows it in copper,** with a texture drawn from the status mark.
- **Approving the agent's plan goes back to full access.**
- **A new chat doesn't keep it,** since it belongs to the task at hand.
- **A chat that's planning when its agent stops is still planning when the agent comes back.**

![The composer in plan mode](../../../spec/screens/plan-mode.png)

When Codex submits a plan for approval, Roundhouse saves it in `.context/plans/` in your workspace. Each chat has its own plan file.

Antigravity submits a plan by writing or updating a plan file. If it only describes the plan in chat, ask it to save the plan for review.

Approve the plan to start implementation, or ask for changes to stay in plan mode.

## The `+`'s menu

Two items:

- **Attach files…,** which opens the file picker.
- **Plan mode,** with `Shift-Tab` beside it, and a check while it's on.

![The menu the composer's + opens, with plan mode checked](../../../spec/screens/composer-menu-planning.png)
