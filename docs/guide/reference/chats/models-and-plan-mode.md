# Models and plan mode

Which model a chat runs, how hard it thinks, and whether it asks before changing anything.

## Choose the agent

The new-workspace dialog offers Claude, Codex and Antigravity. In an existing workspace, the `+` beside the chat tabs offers a new chat for each agent. On desktop, click the model name below your draft to [switch agents in the same chat](../../guides/switch-agents.md) between turns.

On an iPhone or iPad, tapping a repository in **New workspace** asks which agent to start with. In a chat, tap the workspace's name at the top for a new chat with each agent.

For Codex, you can pick a model and effort before creating your first workspace. If the chat uses a [connected ChatGPT plan](../../guides/connect-codex.md), the hub asks OpenAI directly. It can show your choices before a sandbox starts. With the machine’s login, the hub asks the Codex CLI.

All projects and workspaces using the same connected plan share its list. With the machine’s login, each provider gets its own list.

The hub populates each list when a provider connects or an account changes. Connected plans and local or shared machines refresh every hour, and check again after a restart while showing the saved list. Per-workspace sandboxes without a connected plan reuse their saved list per bundled CLI version until Roundhouse updates it. If a refresh fails, you can keep choosing from the saved list while the hub backs off and tries again. If there’s no list to show, choose **Retry**.

Antigravity uses the catalog in this Roundhouse build and starts with Gemini 4 Neon at High effort. Switching models keeps your effort when the model supports it. Otherwise the picker selects the model’s default.

## The model and its effort

The picker in the composer's bottom row has three columns for the agent, model and effort. Choose an agent to see its models, then a model to see its effort levels. It shows the model's name and then the effort, such as `Opus Extra high`.

![The agent, model and effort columns in the open picker](../../../spec/screens/model-picker.png)

| | Choices |
|---|---|
| **Claude models** | `fable`, `opus`, `sonnet` and `haiku` |
| **Codex models** | The models your ChatGPT plan or Codex CLI offers |
| **Antigravity models** | Gemini 4 Neon, Carbon, Hydrogen and Argon; Gemini 3.8 Flash; Claude Opus 5.5 and Sonnet 5.5, when Antigravity is signed in with a Google account rather than a Gemini API key |
| **Effort** | The levels offered by the selected model |

- **Claude’s models are aliases,** which the Claude CLI resolves to its newest of each, so a new model arrives without an update to Roundhouse.
- **A new Claude chat defaults to Opus at Extra high.** Codex uses the first model your ChatGPT plan lists and its default effort, or the defaults from the CLI with a machine login. Antigravity starts on Gemini 4 Neon at High.
- **Each chat keeps its selected model.** When the model offers effort levels, the chat keeps the selected level too.
- **A new chat with the same agent keeps the model and effort of the chat it was opened from.** Switching agents uses that agent’s defaults.
- **A new effort reaches an agent that's already working without stopping it.** Codex and Antigravity accept model, mode and effort changes for their next turn.
- **For Claude, choosing another model writes the conversation to the prompt cache again,** and the picker says how much before you switch. See [Context, compacting and the cache](context-compacting-and-the-cache.md).

## Approval modes

A chat is in one of two:

| Mode | What the agent does |
|---|---|
| **Full access** | Uses any tool without asking, but for the few things its own CLI asks about in any mode, which a setting can allow for you. A chat starts here, unless plan mode was on in the new-workspace dialog |
| **Plan mode** | Works out a plan, and asks before changing anything |

[Full access and plan mode](../../concepts/full-access-and-plan-mode.md) says why full access is where a chat starts.

## Plan mode

- **`Shift-Tab` in the composer turns it on and off,** and so does `Plan mode` in the menu the composer's `+` opens. The new-workspace dialog has both too.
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
