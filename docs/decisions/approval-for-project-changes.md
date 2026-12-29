# A person approves each change an agent makes to project settings

**Status:** Implemented. [Agents across projects](agents-across-projects.md) supersedes the restriction on which projects a chat can reach. [Approvals for hub settings](agents-ask-to-change-hub-settings.md) extend the approval rule.
**First recorded:** 2026-12-12.

An agent finds that every new workspace has to install a compiler. In the same chat it can ask to change the project's [image script](base-image-script.md). It explains why. Roundhouse shows the project, the provider, the exact edit and what saving it will do, including starting a build.

The hub requires a person's approval for each sensitive call to a Roundhouse MCP tool, even in Full access. The agent supplies the reason. Roundhouse works out the change and its consequences from the request and the settings the hub holds.

Any agent in the project can ask. Only a person can approve, and the approval covers the change shown, once. Another edit needs another approval. Reading the project stays available without approval. The [worker's tools](../principles/agents.md#mcp-servers) still reach only its project.

## Chosen over

- **Giving a chat permission when it starts.** A person would have to grant access before seeing the change. The agent that found the problem in another chat would have to hand it over.
- **An admin workspace.** Every agent in the project can work on the same problem. A separate workspace with broader permissions would need rules for who can direct its agents.

## What it costs

If a build fails and the agent needs to save a corrected script, the person has to review the new change.
