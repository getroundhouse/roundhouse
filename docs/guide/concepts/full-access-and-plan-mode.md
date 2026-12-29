# Full access and plan mode

Agents start with full access. They use most tools without asking unless you switch to plan mode.

## Why full access

Agents run side by side. One that stopped to ask before each step would sit waiting until you came back to it, and with several at work, you'd spend the day approving commands. So an agent is left to work, and what you get to judge is the result: the diff, and the pull request.

> [!WARNING]
> Full access means what it says. An agent runs commands and changes files as you. A worktree keeps its files apart from other workspaces', and it isn't a sandbox: nothing stops an agent reaching outside it.

## Plan mode

When you'd rather see the route first, turn on plan mode. The agent works out a plan, and asks before it changes anything.

- **`Shift-Tab` turns it on and off,** in the composer, including in **New workspace**. So does `Plan mode` in the menu the composer's `+` opens.
- **The composer turns copper while it's on,** so it's plain which way a chat is working.
- **A command waits for you.** In plan mode, an agent that wants to run something asks, in the composer's place, with `Allow` and `Deny`.
- **Approving the plan goes back to full access,** and the agent carries it out.

![The composer in plan mode, with a prompt typed](../../spec/screens/plan-mode.png)

Plan mode belongs to the task at hand. A new chat of the same agent keeps the model and effort of the chat it was opened from, and starts with full access.

A chat that's planning when its agent stops is still planning when the agent comes back, so a restart never lets through a change nobody approved.

## What an agent with full access still asks

An agent with full access can still ask for a decision. You can answer in the chat and keep using the composer.

Full access in the workspace doesn’t give the chat permission to [run commands on other computers](../guides/computer-access.md). You can approve a single command or allow further commands in that chat on that computer.

Claude also asks about what its CLI won't do unasked in any mode. It asks before a command that removes something it can't check, such as an `rm -rf` whose target is only known once the command runs, and says why. One of its subagents' commands is asked about the same way.

To have these Claude commands run without asking, turn on **Skip Claude's safety checks** in [Claude Code settings](../reference/settings.md#agents). The hub then allows each one as it's asked, so the chat never waits, whether or not the app is open. It's off to start with, since what Claude asks about is what it couldn't rule out doing harm. Plan mode still asks, and so do questions. Codex and Antigravity run with full access by default; in plan mode Codex uses a read-only sandbox while Antigravity asks before changing files or running commands, and each holds its finished plan for your approval.

[Answer its questions](../guides/answer-its-questions.md) says how to answer each.
