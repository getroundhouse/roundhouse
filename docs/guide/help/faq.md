# FAQ

Short answers.

## Which agents does it run?

Claude, Codex and Antigravity, through [CLIs Roundhouse downloads](../concepts/the-hub.md#agent-downloads). Choose the agent in the new-workspace dialog or from the chat tabs’ `+`. On desktop, [choose who answers next](../guides/switch-agents.md) from the model picker, even while a turn is running. Codex gets its [models and efforts](../reference/chats/models-and-plan-mode.md) from your connected ChatGPT plan or the Codex CLI, and Claude and Antigravity get their lists from their CLIs.

## Do I need an account?

You don’t need a Roundhouse account. Sign in through your agent’s CLI on the machine running the workspace or add a [Claude Code](../reference/settings.md#agents) or [Codex](../guides/connect-codex.md) account to the hub. For pull requests, install `gh` and sign in or add a GitHub account in [Settings](../reference/settings.md#git).

## What does it cost?

Roundhouse is open source, under Apache-2.0. Your agents run on your own agent login, as they would in a terminal. Roundhouse also makes small calls to write titles.

## What is sent to you?

Your agent sends your prompts to its model provider. We don’t get a copy. With a connected ChatGPT plan, the hub also asks OpenAI directly which models and efforts you can use. That lookup sends no prompt. [Where data is kept](../reference/where-data-is-kept.md) has the rest.

## Is a workspace a sandbox?

No. A workspace's worktree keeps its files apart from other workspaces', and that's all. An agent runs commands and changes files as you. [Full access and plan mode](../concepts/full-access-and-plan-mode.md) says how to have one ask first.

## What happens to my agents when I quit the app?

They keep working. A hub, a process outside the app, runs them, and queued prompts still send. On a Mac, allow [background activity](../concepts/the-hub.md#background-activity-on-a-mac) or macOS may stop them when you quit.

## Does my computer have to stay awake?

Yes, since agents run on it. Roundhouse keeps a Mac awake while there's work, and lets it sleep once agents are only waiting on you.

## Can I use it without GitHub?

Yes. Workspaces, chats and the diff work with any git repository. The pull request's bar needs a GitHub remote and `gh`.

## Does my repository need any setup?

No. A setup script helps once a worktree needs installing or building before an agent can run anything. See [Set up your repository](../get-started/set-up-your-repository.md).

## Can several agents work on the same branch?

Several chats can share one workspace, and so one worktree and branch. Agents in different workspaces are each on a different branch.

## I use Conductor. What carries over?

Your repository's settings, scripts and variables work unchanged. See [Coming from Conductor](../get-started/coming-from-conductor.md).

## Where does the name come from?

A roundhouse is the round building where a railway services its locomotives, each in its own stall around one turntable. The mark beside every workspace is one seen from above.

## Can I change it, or build it myself?

Yes. Every line is [on GitHub](https://github.com/getroundhouse/roundhouse), and its [README](../../../README.md#working-on-roundhouse) says how to build it.
