# Using Roundhouse

Roundhouse runs many coding agents at once, each in its own workspace, and takes each one's work from the first prompt to a merged pull request. This guide says how to use it.

New here? Start with the [quickstart](get-started/quickstart.md).

![A workspace in Roundhouse: its chat in the middle, the other workspaces on the left, and its files and pull request on the right](../spec/screens/conversation.png)

## Get started

- [Quickstart](get-started/quickstart.md): from a download to a merged pull request
- [Install](get-started/install.md): what you need, and the previews for Windows and Linux
- [What Roundhouse does](get-started/what-it-does.md): everything the app does, on one page
- [Set up your repository](get-started/set-up-your-repository.md): a setup script, and the files a new worktree needs
- [Coming from Conductor](get-started/coming-from-conductor.md): what works unchanged

## Concepts

- [Workspaces, projects and chats](concepts/workspaces.md): what each one is, and what it owns
- [Agents working together](concepts/orchestration.md) in workspaces and chats
- [Projects](concepts/projects.md) with one or more repositories
- [The hub](concepts/the-hub.md): why agents keep working with the app closed
- [Full access and plan mode](concepts/full-access-and-plan-mode.md): what an agent does without asking
- [Who agents are on GitHub](concepts/who-agents-are-on-github.md): an account you add, and your own machine's login
- [The window](concepts/the-window.md): what each part of the app is called
- [The browser](concepts/the-browser.md): a Chrome on the hub's computer, for pages a fetch can't read
- [Roundhouse Link](concepts/roundhouse-link.md): the relays and public address Roundhouse runs for a hub, and what it keeps

## Guides

- [Connect to another machine's hub](guides/connect-another-hub.md): control a Mac's workspaces from another desktop
- [Computer access](guides/computer-access.md) to run commands on your other computers from one chat
- [Reach a nearby hub without internet](guides/reach-a-nearby-hub.md) on a shared network
- [Check the hub connection](guides/check-the-hub-connection.md) to see which path carried traffic during a delay
- [Keep a server's hub up to date](guides/keep-a-servers-hub-up-to-date.md): it updates itself once nobody is using it
- [Choose accounts, machines and workspace scripts](guides/choose-agents-and-machines.md) for new work
- [Set up a project on a provider](guides/set-up-a-projects-providers.md): a base image with your tools and build, so new workspaces start warm
- [Give agents access to AWS](guides/give-agents-access-to-aws.md) through an IAM role for each project
- [Choose a drive for Local workspaces](guides/choose-local-storage.md) and managed clones
  - [Review a tool request](guides/review-a-tool-request.md) when an agent asks to change your project’s settings or your hub’s
- [Use your ChatGPT plan with Codex](guides/connect-codex.md) on this machine or another one
- [Add an MCP server to a project](guides/add-a-project-mcp-server.md) and choose which account its agents use
  - [Find an MCP server](guides/find-an-mcp-server.md) by name or URL
  - [Use your own OAuth client for an MCP server](guides/use-an-oauth-client.md)
- [Start a workspace](guides/start-a-workspace.md) with or without a first prompt
- [Keep workspace and chat titles up to date](guides/keep-titles-up-to-date.md) as the work changes
- [Hand a task to an agent](guides/hand-a-task-to-an-agent.md): make a workspace, and say what to work on
- [Point an agent to another workspace](guides/link-to-a-workspace.md) to share its chats or changes on the same hub
- [Know when an agent needs you](guides/know-when-an-agent-needs-you.md): the mark, a bright title, and notifications
- [Set a goal](guides/set-a-goal.md) to let Codex work toward an outcome across turns
- [Choose a model for your work](guides/choose-a-model.md) by level or by name
  - [Customize your model choices](guides/customize-model-levels.md) and set the starting level for new workspaces
- [Switch agents in a chat](guides/switch-agents.md) to pick up where another agent left off
- [Find out why a chat stopped](guides/chat-diagnostics.md) by checking what happened to your prompt
- [Rebuild context and retry](guides/rebuild-context-and-retry.md) when the model keeps refusing a request
- [Steer or queue while it works](guides/steer-or-queue.md): send a prompt now, or for when the agent finishes
- [Send photos from an iPhone or iPad](guides/send-photos-on-iphone.md) with the camera, photo picker or clipboard
- [Dictate a prompt](guides/dictate-a-prompt.md): say it rather than type it, heard on your computer
- [Talk with the agent](guides/talk-with-the-agent.md): out loud, hearing it answer, while it goes on working
- [Answer its questions](guides/answer-its-questions.md): questions, and approvals in plan mode
- [Inspect repeated tool calls](guides/inspect-repeated-calls.md) to see what the agent sent and what came back each time
- [Inspect an edit](guides/inspect-an-edit.md) in the chat and switch between a file and its workspace diff
- [Review its changes](guides/review-its-changes.md): read the diff, and comment on it for the agent
- [Review a range of lines](guides/comment-on-lines.md) to follow a link or comment on a block of code
- [Take a pull request to merge](guides/take-a-pull-request-to-merge.md): the one thing in the way, and what to do about it
- [Watch context and limits](guides/watch-context-and-limits.md): how full a chat is, and what's left of your plan
- [Switch workspaces on iPhone](guides/switch-workspaces-on-iphone.md) and return to your place in a chat
- [Switch workspaces, run commands and search transcripts](guides/search.md)
- [Archive a project](guides/archive-a-project.md) and bring it back, remove a repository or delete archived work
- [Archive and restore](guides/archive-and-restore.md): put a finished workspace away, and bring one back

## Reference

- [Chats](reference/chats.md): everything a chat does
  - [Prompts and the queue](reference/chats/prompts-and-the-queue.md)
  - [Questions and approvals](reference/chats/questions-and-approvals.md)
  - [Models and plan mode](reference/chats/models-and-plan-mode.md)
  - [Context, compacting and the cache](reference/chats/context-compacting-and-the-cache.md)
  - [What a chat shows](reference/chats/what-a-chat-shows.md)
  - [Finding, tabs and closing](reference/chats/finding-tabs-and-closing.md)
- [Workspaces](reference/workspaces.md): making one, its setup, its title, and archiving
- [The diff](reference/the-diff.md): changes, files, and comments
- [Pull request states](reference/pull-request-states.md): what the bar says, and what it offers
- [The status mark](reference/the-status-mark.md): what each part of it means
- [Keys](reference/keys.md): the app's keyboard shortcuts
- [Settings](reference/settings.md): what each setting does
- [Repository settings](reference/repository-settings.md): scripts, files to copy, and variables
- [The command line](reference/command-line.md): the `roundhouse` command, for the hub and paired devices
- [Updates](reference/updates.md): how the app updates without stopping agents
- [Where data is kept](reference/where-data-is-kept.md): on your disk, and what leaves it

## Help

- [Troubleshooting](help/troubleshooting.md): when something isn't working
- [FAQ](help/faq.md): short answers

## Roadmap

- [Roadmap](roadmap.md): what's built, and what's designed and not built
