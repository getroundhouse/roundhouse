# Agents and their tools

**Design the experience Roundhouse should offer, even when only one agent supports it.** Define each [capability](../decisions/typed-capabilities.md) once. Each adapter translates between that shared contract and its agent's CLI.

## What an agent can do

- **Keep the agent's protocol and tool names in its adapter.** Describe the agent in [`AgentDescription`](../../crates/protocol/src/model/agent/description.rs). The hub and clients should use those descriptions and capabilities instead of branching on agent kind. *Not built:* the hub and desktop settings still branch in places.
- **For a running agent, use that run's claims.** Capabilities can vary with the CLI version and account. Clients offer only supported actions and the [hub checks each request](../../crates/hub/src/scheduling/controlling.rs) before forwarding it.
- **Roundhouse holds whatever must outlive an agent.** Disable agent memories and schedules where possible, since Roundhouse can't restore them on another machine. Leave the CLI's settings in its files so there's no second copy to drift.

## Agent output

**Normalize output into shared typed events.** Use [`Call` and `CallOutput`](../../crates/protocol/src/capability/calls/) for tools. An unfamiliar tool is still a call (`Call::Other`). For an [unrecognized event](../../crates/agents/src/claude/normalize/tests/messages.rs), keep the raw line with `AgentOther` so a later build can interpret it. Discard a line only by identifying its kind and explaining why.

**Treat output as untrusted.** Parse any line without panicking. [Validate paths](../../crates/worker/src/worktree_file/paths.rs) for the requested operation. When reading a worktree file, resolve symlinks and check that the destination is inside the worktree. Chat links and embedded images can also name outside files by absolute path.

**Agent output can't authorize an action or establish a fact the hub owns.** If a worker sends an event resolving a project approval, the [hub records a warning](../../crates/hub/src/session/ingest.rs) and leaves the approval unchanged.

## MCP servers

**The hub defines and runs the [`roundhouse` tools](../decisions/hub-serves-roundhouse-tools.md).** A hub upgrade can then change the tools while workers keep running. The [worker checks the session token and forwards the request](../../crates/worker/src/tools/http/connection.rs). The [hub verifies the chat, run and worker connection](../../crates/hub/src/hub/agent_calls.rs) before acting.

**A chat can [work across projects](../decisions/agents-across-projects.md), but its worker receives only [its project's tool servers](../decisions/project-tool-servers.md).** The worker [proxies calls](../../crates/worker/src/tools/proxy/mod.rs) so agents don't need the servers' credentials. Keep these connections separate from servers configured in the CLI.

**The hub decides when to ask an agent to reconnect automatically.** Wait for the [worker to apply the change](../../crates/hub/src/worker_link/following/tool_servers.rs). Match the server by the ID the hub assigned, since the CLI can supply a server with the same name. [Check the run's capabilities and wait until the turn ends](../../crates/hub/src/session/had_servers/had.rs) to avoid interrupting calls.

## Tool answers and instructions

- **An agent can read every list to the end**, including nested lists. Return a continuation whenever items are left out. With unchanged data and filters, [following every page returns each match exactly once](../../crates/hub/src/hub/tools/mcp/reads/tests.rs).
- **Keep shared instructions true whatever tools a launch has.** Claude can keep its first instructions until the chat is compacted.
