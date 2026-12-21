# Agents, their adapters and the worker's tools

## Adapters

**Only the adapter knows an agent's protocol and tool names.** Normalize output into typed events and fields. Use `Call` and `CallOutput` for tools, with `Call::Other` for calls that fit no specific variant.

- Treat output as untrusted. Normalizers must accept any line without panicking. The worker resolves symlinks before checking that a referenced file is inside the worktree.
- Drop a line only by identifying its kind and giving a reason. Never discard by pattern. Preserve unrecognized raw lines in `AgentOther` events for later translation.
- Describe differences in `AgentDescription` beside the adapter. The daemon supplies descriptions and model sources to the hub, and clients get them through `AgentCatalog`. Neither branches on agent kind or maintains a separate catalog.
- Where possible, disable agent state that outlives the process, such as memories and schedules. Roundhouse can't track it or restore it after an instance is replaced.

## What a chat asks of an agent

**The current run's claims determine what's available.** Clients offer only what the session record says the run supports. The hub checks each request's required capabilities before forwarding it and rejects unsupported requests. Roundhouse owns queues, conversation names, worktrees and account sign-in independently of agent capabilities.

**Choosing a model edits the composer.** The hub saves the agent, model, effort and speed for the next prompt. Each submission carries its own choice. A prompt from another chat or the hub inherits the receiving chat’s current execution settings when the hub accepts it. Work that resumes by itself keeps those settings.

**A steer keeps the agent, model and speed.** It can change effort once the run has taken earlier prompts and confirms the new effort applies mid-turn. Other changes wait for a turn boundary. The hub can resume the same conversation with another model or effort. A change of agent starts a fresh conversation and uses that agent’s account selection, even when returning to an earlier agent. A waiting prompt keeps its choice through both changes.

Every launch specifies the current conversation’s model, approval mode and effort. The CLI reads other settings from the machine and repository. Accounts on one machine share machine settings. Use repository settings for managed workers. Roundhouse keeps no second copy.

## Tool servers

The hub sends the worker the full set of [servers assigned to its project](../decisions/project-tool-servers.md) on connection and whenever the set changes. At launch, the worker passes every server to the agent, even before sign-in. Keep [hub-managed servers](../decisions/hub-holds-tool-servers.md) separate from the CLI's configuration. Leave that configuration untouched and let the CLI resolve name collisions.

**The hub decides when a running agent needs to reconnect.** Reconnect automatically only after the worker confirms that the hub manages the server and that the worker has applied the update. A matching name alone is insufficient. Require the run to support reconnecting in its current state.

| Run's connection | When to reconnect automatically |
|---|---|
| Disconnected | Sign-in or an edit beyond a rename |
| Connected | The tools may have changed, as with a new URL or query, or a forced save after a failed check |

A renewal, rename or key already used by the run's calls needs no reconnect. Ask as soon as the agent is between turns because reconnecting can interrupt calls and delay prompts. Clients display the hub's pending reconnects and the run's reported outcome. Keep automatic reconnect errors out of the chat.

Count one delivered request per change. Retry undelivered requests when next eligible. A refusal or failed connection counts as delivery. A manual Reload counts too. *Unconfirmed:* after a hub restart a run may be asked again because delivery isn't persisted.

Users can reload any server the run supports reloading, including a connected one. Never reconnect the worker's tool server. A failed reconnect can prevent Claude from checking running tasks.

## The worker's tools

- Authenticate the calling chat against the serving worker. Agents can [work together across projects on the same hub](../decisions/agents-across-projects.md). A project filter narrows a search. It doesn't limit what a chat can reach.
- Give a worker access only to the tool servers assigned to its project.
- Write complete results for the agent separately from the app's presentation. In particular, distinguish a queued pull request from a merged one.
- **An agent can read a list to the end.** This includes lists inside an answer. If a tool leaves out matching items to fit its answer, it tells the agent how to get the next page with the same filters. When the list stays the same, following the pages returns each match once. Narrowing a search can still leave matches out of reach.
- Keep the shared system prompt valid with or without each tool. Claude can retain the first prompt until compaction while tools change at each launch. Describe tools as a group in the prompt and server instructions.
