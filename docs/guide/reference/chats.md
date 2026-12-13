# Chats

A chat is one conversation with one agent, in a workspace's worktree. This page says what a chat is made of, and the pages under it have every rule.

![A finished turn in a chat](../../spec/screens/conversation.png)

## What a chat has

- **An agent,** Claude, Codex or Antigravity through its CLI, started when the chat's first prompt is sent. Closing the chat stops it.
- **A model and an effort,** which the chat names itself, so your own CLI settings don't decide them.
- **An approval mode:** full access, or plan mode.
- **A history,** which the hub keeps, so it's there after the agent has gone, in every client.
- **A queue** of prompts for when the agent finishes.
- **A title,** written from its first prompt. Until then it's Untitled.

A workspace can have several chats, each with its own agent, all in the same worktree.

## A turn

A turn runs from a prompt until the agent finishes responding. While it lasts, the chat ends with the working line: the mark with its light sweeping, and how long the turn has taken so far. When Claude or Codex tries a failed request to the model again, the line says so after the time, such as `Trying the request again · 3 of 10 · 503`. It clears that message when the agent writes again or the turn ends.

A finished turn ends with how long it took and when it ended, such as `1m, 48s · 2:15 PM`, and a button that copies the agent's final message. On a Mac, the speaker before it reads that message aloud, as [What a chat shows](chats/what-a-chat-shows.md#a-finished-turn) says. A stopped turn says `Stopped`, and one that failed says why, in red.

When Claude or Codex ends a turn because a request to the model failed, a red card explains why in the CLI's words. If the CLI reports when a limit resets, the card shows that too. `Retry` asks the agent to carry on, with whatever model the chat runs now, so choosing another model, then `Retry`, gets past one model's limit. It goes once you send anything.

![A turn that failed on a usage limit, with Retry](../../spec/screens/request-failed.png)

When a request fails the same way again before anything else happens, as when the agent keeps picking up by itself after its background work while you're at your limit, the chat keeps one card for them. It says how many times, such as `3 times`, and has a line for what started each try: your prompt, the turn partway through, or the tasks the agent picked up after. Past four, the earlier ones fold under a line such as `2 earlier`, which opens them.

![Three failures in a row, in one card](../../spec/screens/request-failed-in-a-row.png)

What the agent's CLI says itself, such as `Set model to opus (claude-opus-5-5)`, is its own muted line, so it isn't taken for the agent's words.

An agent can end a turn with work still going, such as a test run. The chat lists [what's running in the background](chats/what-a-chat-shows.md#work-in-the-background). When a Codex command finishes, the chat keeps its result. Send a prompt if you want Codex to act on it.

When an agent picks up again by itself, the new turn starts with a line for each task that ended, saying how. If the new turn's request fails before it does anything, as on a usage limit, those lines are in the failure's card instead.

## The composer

Where you type. Its bottom row has:

| Part | What it does |
|---|---|
| `+` | Attaches files, and turns plan mode on and off |
| The model picker | Chooses the model and its effort |
| The plug | The chat's MCP servers and the tools each offers |
| The limits' bars | What's left of your account's limits, when the agent reports them |
| The context's ring | How full the context is, when the agent reports it |
| Send | Sends what's typed. While the agent is on a turn, it offers to stop it |

What's typed and attached is kept by the hub until it's sent. It's there when the app opens again, and a prompt that can't be sent comes back to it. Closing the chat lets go of it.

### The chat's MCP servers

While the chat has an MCP server, a plug sits before the limits' bars. Rest the pointer on it or Tab to it to see the chat's servers.

- **Built in** lists the servers Roundhouse gives the agent, such as `browser` when browsing is on.
- **Added in Roundhouse** lists the servers you added in [Settings](settings.md#mcp-servers), by the names you gave them.
- **From Claude Code**, **From Codex** or another agent's name lists servers set up in its CLI.

A server can supply its own icon. If it doesn't, Roundhouse can recognize some services by the address you saved. A server known only by name gets a plug.

![The chat's MCP servers grouped by where they came from](../../spec/screens/mcp-servers.png)

Choose a server with a right arrow to see its tools, in alphabetical order. Choose a tool with an arrow to read what it does and which inputs it takes. This never runs the tool. Some agents give only tool names or a count.

![The browser's tools with a short description of each](../../spec/screens/mcp-tools.png)

![The description and inputs of the browser's handle_dialog tool](../../spec/screens/mcp-tool.png)

Click a row or press Enter with the row in focus. **Back** returns to your place. Escape or a click outside closes the card.

| A server says | Which means |
|---|---|
| `14 tools`, or `Connected` | The agent has it |
| `Starting` | Its CLI is still connecting to it, as it does when you've just signed in to it, edited it or reloaded it |
| `Can't be reached`, with **Reload** | Its CLI couldn't connect. Codex says why, after it |
| **Sign in** | It's one of the hub's that needs you to sign in to it, and the plug is amber until you do. The button opens its page in your browser, and signs in for every chat |
| `Wants more access`, with **Sign in** | It's one of the hub's that works, and refused a call that needs more than you allowed. Signing in again asks to be allowed that too |
| `Signing in` | Its page waits in your browser for you to approve it, as [Settings](settings.md#sign-in) says |
| `Sign in from its CLI`, with **Reload** | It's one set up in the CLI, which you sign in to there, such as with `codex mcp login`, then reload here |
| `When its turn ends`, with **Reload** | You've signed in to it or edited it, and the agent connects to it again once its turn ends. **Reload** has it connect now |
| `Not connected`, with a round arrow | It was added to the hub after the agent started, and a Codex or Antigravity agent connects to it once it's idle, as [Settings](settings.md#add-a-server) says. The arrow restarts the agent, so it connects now |
| `Removed` | It was removed from the hub after the agent started |
| `Turned off` | The CLI's own settings turn it off |
| Nothing | The agent hasn't said |

**Reload** has the running agent connect to the server again, in the middle of a turn too, once you've started the server, or fixed what kept it from being reached. Codex tries every server that failed, whichever one you reload.

In a Claude chat, a server that works has a round arrow while you point at its row, or come to it with Tab, for when its tools have changed. A call the agent has made to it fails as it's reloaded. Claude takes nothing else while it connects, so **Stop** and what you send wait, for up to 30 seconds. If the server can't be reached by then, the agent loses it until you reload it again.

The round arrow of a server that isn't connected yet asks first if restarting would stop the agent's turn, or commands it has running in the background. The conversation picks up where it was.

There's no **Reload** while the agent isn't running, or in an Antigravity chat, where a server that failed is tried again at your next prompt.

Once you've signed in, an agent that was started with the server connects to it once its turn ends, or at once if it's on none. Antigravity does at your next prompt. An agent connects again by itself to a server you edit, too, as [Settings](settings.md#edit) says.

When a sign-in comes to nothing, why is on the line under the server, and **Sign in** starts it again. Settings › MCP servers shows the sign-in too, with a button that opens its page again and one that cancels it.

An agent says which servers it has as it starts on a turn, so until then the servers in its CLI's settings say `Not known yet`. Antigravity never says, so only the hub's servers are listed there.

## The parts of a chat

- [Prompts and the queue](chats/prompts-and-the-queue.md): sending, attaching files, steering, queueing and stopping.
- [Questions and approvals](chats/questions-and-approvals.md): what an agent asks, and how to answer.
- [Models and plan mode](chats/models-and-plan-mode.md): which model, how hard it thinks, and whether it asks first.
- [Context, compacting and the cache](chats/context-compacting-and-the-cache.md): what fills up, and what it costs.
- [What a chat shows](chats/what-a-chat-shows.md): tool calls, thinking, steps, subagents and work in the background.
- [Finding, tabs and closing](chats/finding-tabs-and-closing.md): the outline, Find, titles, tabs, and reopening a closed chat.
