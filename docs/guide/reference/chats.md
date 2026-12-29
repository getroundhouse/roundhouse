# Chats

A chat keeps your conversation in a workspace's worktree. On desktop you can [switch agents between turns](../guides/switch-agents.md). This page says what a chat is made of, and the pages under it have every rule.

![A finished turn in a chat](../../spec/screens/conversation.png)

## What a chat has

- **An agent,** Claude, Codex or Antigravity through its CLI, started when the chat's first prompt is sent. Closing the chat stops it.
- **A saved choice of agent, model, effort and speed** for your next prompt. It can differ from the one running now.
- **An approval mode:** full access, or plan mode.
- **A history,** which the hub keeps, so it's there after the agent has gone, in every client.
- **A queue** of prompts for when the agent finishes.
- **A title,** written from its first prompt. Until then it's Untitled. You can [keep it up to date](../guides/keep-titles-up-to-date.md) as the task changes.

A workspace can have several chats, each with its own agent, all in the same worktree.

## A turn

A turn runs from a prompt until the agent finishes responding. While it lasts, the chat ends with the working line: the mark with its light sweeping, and how long the turn has taken so far. When Claude or Codex tries a failed request to the model again, the line says so after the time, such as `Trying the request again · 3 of 10 · 503`. It clears that message when the agent writes again or the turn ends.

A finished turn ends with how long it took and when it ended, such as `1m, 48s · 2:15 PM`, and a button that copies the agent's final message. On a Mac, the speaker before it reads that message aloud, as [What a chat shows](chats/what-a-chat-shows.md#a-finished-turn) says. A stopped turn says `Stopped`, and one that failed says why, in red.

When Claude or Codex ends a turn because a request to the model failed, a red card explains why in the CLI's words. If the CLI reports when a limit resets, the card shows that too. `Retry` asks the agent to carry on in its saved conversation using the model now selected. If you hit one model's limit, choose another model, then click `Retry`.

The arrow beside `Retry` offers [Rebuild context and retry](../guides/rebuild-context-and-retry.md). It asks the same agent to continue immediately in a new conversation, with recent history from the chat. The controls disappear once you send anything.

![A turn that failed on a usage limit, with Retry](../../spec/screens/request-failed.png)

When a request fails the same way again before anything else happens, as when the agent keeps picking up by itself after its background work while you're at your limit, the chat keeps one card for them. It says how many times, such as `3 times`, and has a line for what started each try: your prompt, the turn partway through, or the tasks the agent picked up after. Past four, the earlier ones fold under a line such as `2 earlier`, which opens them.

![Three failures in a row, in one card](../../spec/screens/request-failed-in-a-row.png)

What the agent's CLI says itself, such as `Set model to opus (claude-opus-5-6)`, is its own muted line, so it isn't taken for the agent's words.

An agent can end a turn with work still going, such as a test run. The chat lists [what's running in the background](chats/what-a-chat-shows.md#work-in-the-background). When a Codex command finishes, the chat keeps its result. Send a prompt if you want Codex to act on it.

When an agent picks up again by itself, the new turn starts with a line for each task that ended, saying how. If the new turn's request fails before it does anything, as on a usage limit, those lines are in the failure's card instead.

## The composer

Where you type. Its bottom row has:

| Part | What it does |
|---|---|
| `+` | Attaches files, and turns plan mode on and off |
| The [model picker](../guides/choose-a-model.md) | Chooses a level or a specific agent, model, effort and speed |
| The plug | The chat's MCP servers and the tools each offers |
| The limits' bars | What's left of your account's limits, when the agent reports them |
| The context's ring | How full the context is, when the agent reports it |
| Send | Sends what's typed. While the agent is on a turn, it offers to stop it |

What's typed and attached is kept by the hub until it's sent. It's there when the app opens again, and a prompt that can't be sent comes back to it. Closing the chat lets go of it.

### The chat's MCP servers

While the chat has an MCP server, a plug sits before the limits' bars. Rest the pointer on it or Tab to it to see the chat's servers.

- **Built in** lists the servers Roundhouse gives the agent, such as `browser` when browsing is on.
- **Added in Roundhouse** lists the servers you added to this workspace’s project in [Settings](settings.md#mcp-servers), by the names you gave them.
- **From Claude Code**, **From Codex** or another agent's name lists servers set up in its CLI.

A server can supply its own icon. If it doesn't, Roundhouse can recognize some services by the address you saved. A server known only by name gets a plug.

![The chat's MCP servers grouped by where they came from](../../spec/screens/mcp-servers.png)

Choose a server with a chevron (›) to see its tools in alphabetical order. Choose a tool with a chevron to read what it does and which inputs it takes. This never runs the tool. Some agents give only tool names or a count.

![The browser's tools with a short description of each](../../spec/screens/mcp-tools.png)

![The description and inputs of the browser's handle_dialog tool](../../spec/screens/mcp-tool.png)

Click a row or press Enter with the row in focus. **Back** returns to your place. Escape or a click outside closes the card.

Choose the right arrow (→) to connect sooner or the circular arrow to try again after a failure. Both say **Connect now** when you point at them. Codex retries every failed server together, whichever one you choose. Each row shows its own progress.

![Figma will connect when idle and Notion has a circular arrow to try again](../../spec/screens/mcp-servers-waiting.png)

| A server says | What it means |
|---|---|
| `14 tools` or `Connected` | The agent has it |
| `Connects when idle` | The server was added after the agent started. Connecting now restarts the agent. Roundhouse asks first if that would stop a turn or background commands. The conversation picks up where it was |
| `Connects after this turn` | The agent will connect when it finishes this turn. The right arrow connects now without restarting the agent |
| `Updates after this turn` | The agent can still use the current tools. Open the list and choose **Reload** to apply a saved change now |
| `Connecting…` | The agent is connecting to the server |
| `Couldn’t connect` | The reason appears under the name when the agent gives one. Choose the circular arrow to try again |
| **Sign in** | It's one of the hub's that needs you to sign in to it, and the plug is amber until you do. The button opens its page in your browser, and signs in for every chat in this project |
| `Wants more access`, with **Sign in** | It's one of the hub's that works, and refused a call that needs more than you allowed. Signing in again asks to be allowed that too |
| `Signing in` | Approve the sign-in in your browser. If you closed the page, choose the link icon beside `Signing in` to reopen it |
| `Sign in from its CLI` | Sign in there, for example with `codex mcp login`, then choose the circular arrow here |
| `Removed` | It was removed from the hub after the agent started |
| `Turned off` | The CLI's own settings turn it off |
| Nothing | The agent hasn't said |

To check for new tools on a working server in Claude Code, open its tool list and choose **Reload**. If there's no list, point at the row or Tab to its circular arrow. **Reload** is available only when the running agent can reload that server.

![A saved change and the Reload button below Figma's tools](../../spec/screens/mcp-tools-deferred.png)

Reloading interrupts any call Claude Code is making to that server. Anything you send waits while Claude Code reconnects, for up to 30 seconds. If you press [Stop](../guides/steer-or-queue.md#stop), the reconnect shares the five seconds Claude Code has to stop its work. If it connects, the card says `Connected` and the tools appear at the start of the next turn. If it fails, try again from the server list.

Antigravity tries a failed server again at your next prompt.

Once you've signed in, an agent that was started with the server connects to it once its turn ends, or at once if it's on none. Antigravity does at your next prompt. An agent connects again by itself to a server you edit, too, as [Settings](settings.md#edit) says.

Closing the card leaves the sign-in running. To start over, choose **Cancel**, then **Sign in** on the same row. You can also finish signing in from [MCP servers in project settings](settings.md#sign-in). The account applies to all chats in this project.

If **Sign in** is dimmed, hover over it to see why. Finish or cancel any sign-in already open in this project. You can still sign in from another project.

If the sign-in fails, the reason appears under the server name. Choose **Sign in** to try again. To review a change you started in Settings, return to the project’s **MCP servers** page.

An agent lists its servers when it starts a turn. Until then, the card says `Server list not known yet`. Antigravity never says, so only the hub's servers are listed there.

## The parts of a chat

- [Prompts and the queue](chats/prompts-and-the-queue.md): sending, attaching files, steering, queueing and stopping.
- [Questions and approvals](chats/questions-and-approvals.md): what an agent asks, and how to answer.
- [Models and plan mode](chats/models-and-plan-mode.md): which model, how hard it thinks, and whether it asks first.
- [Context, compacting and the cache](chats/context-compacting-and-the-cache.md): what fills up, and what it costs.
- [What a chat shows](chats/what-a-chat-shows.md): tool calls, thinking, steps, subagents and work in the background.
- [Finding, tabs and closing](chats/finding-tabs-and-closing.md): the outline, Find, titles, tabs, and reopening a closed chat.
