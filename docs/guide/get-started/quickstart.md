# Quickstart

From a download to a merged pull request, on a Mac.

## Before you start

You need:

- **A Mac with Apple silicon.** For the Windows and Linux previews, see [Install](install.md).
- **Git.** You can create a repository when you add a project.
- **A login for your agent.** Sign in through its CLI on the machine running the workspace or connect [Claude Code](../reference/settings.md#agents) or [Codex](../guides/connect-codex.md) to the hub. Antigravity uses the machine’s login. By default, Roundhouse [downloads the CLI it runs](../concepts/the-hub.md#agent-downloads).
- **GitHub's CLI, `gh`,** for the pull request, with a GitHub account added in [Settings](../reference/settings.md#git), or logged in. Everything before that works without it.

> [!WARNING]
> Every agent has full access. It runs commands and changes files as you, without asking, and a worktree is a directory, not a sandbox. [Full access and plan mode](../concepts/full-access-and-plan-mode.md) says how to have an agent ask first.

## 1. Install

[Download Roundhouse](https://releases.getroundhouse.dev/channels/stable/Roundhouse-macos-arm64-Portable.zip), unzip it, move it to Applications, and open it.

## 2. Add a project

Click the `+` below **Search** in the sidebar and choose **Add project**. Choose **New repository…** to start from scratch or **From a folder…** to use a folder on this computer. You can also pick a repository from GitHub if you've connected a GitHub account in [Settings](../reference/settings.md#git). Check the [project's name and repositories](../concepts/projects.md), then click **Add project**.

## 3. Hand over a task

Click the `+` beside the project, or press `Cmd-N`. Say what to work on, and press Return.

![A task described in the new-workspace dialog, with a screenshot to go with it](../../spec/screens/new-workspace-written.png)

Roundhouse makes a workspace for the task: its own worktree and branch, with an agent already at work on your prompt.

## 4. Let it work

A light sweeps the workspace's mark while the agent works. You don't have to watch. Hand over another task or quit the app and let the agent carry on. On a Mac, allow [background activity](../concepts/the-hub.md#background-activity-on-a-mac) first.

When it finishes, the workspace's title turns bright in the sidebar until you've read the reply. To say more while it works, type and press `Enter`.

## 5. Review the changes

The sidebar on the right lists every file the workspace changes. If it's hidden, press `Cmd-Shift-B` to open it. Click a file to see its diff.

![A file's diff, with a comment on a changed line](../../spec/screens/diff.png)

To ask for a change, hover a line, click its add button, and write a comment. Then ask the agent to address your comments, and it reads them with Roundhouse's tools. `Add to chat`, beside a comment, puts that one in the composer instead.

## 6. Merge it

Press `Cmd-Shift-P`. That asks the agent to commit, push and open a pull request.

From then on, the bar at the top of the sidebar on the right says the first thing in the way of merging, and offers the one thing to do about it. When it's green and says `Ready to merge`, click `Merge`.

## 7. Archive the workspace

Once the pull request is merged, the bar offers `Archive`. That removes the worktree and keeps the branch.

## Where to go next

- [Set up your repository](set-up-your-repository.md), so each new worktree can build and run.
- [What Roundhouse does](what-it-does.md), for everything else the app does.
- [Know when an agent needs you](../guides/know-when-an-agent-needs-you.md), once you have several at work.
- [Keys](../reference/keys.md), for the shortcuts.
