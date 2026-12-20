# The hub serves the `roundhouse` MCP server through the worker

**Status:** Decided.
**First recorded:** 2026-12-13, in #3900.

The hub lists the tools, checks their arguments and runs them in the calling chat's workspace and project. When a hub takes over a running worker, the hub can answer the next request with its own definitions and handlers. Listing the tools costs a trip to the hub.

The worker keeps the [HTTP listener on 127.0.0.1](worker-tools-over-mcp-http.md) and checks the agent's session token. It forwards the request on its connection to the hub. When a call needs files, the hub asks that worker to read them from the caller's worktree.

Rolling the hub back to a build that predates forwarding leaves agents on a forwarding worker without `roundhouse` tools until the worker is replaced or the hub is updated. We accept that gap to keep a single implementation of the tools.

## Chosen over

- **The worker serves the tools and asks the hub for each operation.** A worker kept through a hub update can offer only the tools it shipped with. Each new operation needs a worker protocol change.
- **Agents connect directly to the hub.** An agent on another machine would need a route to the hub and credentials for it.
