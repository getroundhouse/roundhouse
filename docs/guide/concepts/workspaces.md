# Workspaces, projects and chats

A project holds workspaces, and a workspace holds chats. The workspace is how you hand work over, and its branch and pull request are how the work comes back.

## A project holds one or more repositories

Each workspace belongs to one [project](projects.md), even if you group workspaces from several projects in a section. When a project has several repositories, choose one for each workspace. You can work on the same repository in several workspaces.

## A workspace is one task

A workspace is everything one piece of work needs, kept apart from every other:

- **A git worktree,** another checkout of the repository, in `~/roundhouse/workspaces` by default on [Local](../guides/choose-local-storage.md).
- **A branch,** made as the workspace is.
- **Ten ports,** so its servers don't collide with another workspace's.
- **Chats,** each with an agent at work in the worktree.

Because each workspace has its own files, agents in different workspaces never get in each other's way. One can run the tests while another rewrites the module they test. To see an edit, open the workspace where you made it. Another workspace picks it up when you bring that change into its branch.

A worktree is a directory, not a sandbox. An agent can read and change anything you can.

## A name and a title

A workspace has both, and they're different things:

- **Its name,** such as `euston`, is the name of its directory and the default prefix for its branches. The directory keeps its name so a running agent can still find its files.
- **Its title** is what the sidebar shows, such as “Fix login redirect”. It starts with your first prompt. You can rename it or [let it follow the work across chats](../guides/keep-titles-up-to-date.md).

The branch starts as `euston/start`. Roundhouse asks the agent to rename it for the work, such as `euston/login-redirect`, before the first commit or push. After the first push, the agent should rename the branch only if you explicitly ask.

## A chat is a conversation with an agent

A workspace starts with one chat. On desktop you can [switch agents in the same chat](../guides/switch-agents.md) between turns. `Cmd-T` adds another chat, which shares the worktree. Use a second chat for a side question, or to have another agent review the first one's work.

Closing a chat stops its agent and keeps its history, so it can be reopened.

## When to make a new workspace

Make a new workspace when the work should end as its own pull request. Make a new chat when it's part of the same change. You can [ask an agent to start either one](orchestration.md).

## From a prompt to a merge

A workspace's life follows the work:

1. You make it, and say what to work on.
2. Its agent works, and you review what changes.
3. Its branch becomes a pull request, which merges.
4. You archive it, which removes the worktree and keeps the branch and the chats' history.

[Hand a task to an agent](../guides/hand-a-task-to-an-agent.md) starts at the first step, and [Workspaces](../reference/workspaces.md) has every rule.
