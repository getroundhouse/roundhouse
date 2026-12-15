# Agents can work together across projects on one hub

**Status:** Implemented.
**First recorded:** 2026-12-14.

An agent changing a service can find the chat working on its client, ask it to try the change and follow its reply. The two projects can have separate repositories, machines and tool servers.

The hub checks which chat is calling. That chat can find, read and manage workspaces and chats in any project on the hub. A new workspace stays in the caller’s project unless the agent chooses another.

A project link identifies the project by ID because names can change or repeat. An agent can pass the link to a tool or put it in a reply. A person can follow it to the project in the workspace list, even before it has a workspace.

## Chosen over

- **Keeping agents in their project.** A person would have to carry messages and results between projects, even when they work on both together.

## What it costs

A project on the hub can’t keep its chats or changes private from another project. A chat can ask an agent in another project to use tools available there.
