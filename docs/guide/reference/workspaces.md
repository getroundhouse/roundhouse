# Workspaces

Making a workspace, its setup, its name and title, and archiving it. [Workspaces, projects and chats](../concepts/workspaces.md) says what a workspace is.

## New workspace

Press `Cmd-N` or choose **New Workspace** from the File menu. **Create** in the sidebar and on Home opens the same composer in the main pane. You can type right away. Roundhouse waits to make the worktree until you send something or choose **Create empty workspace**.

![New workspace with a blank composer and the option to create an empty workspace](../../spec/screens/new-workspace.png)

- **Check the project above the composer.** The sidebar’s **Create** and `Cmd-N` start with the project you filtered to, or the current project. Choose a repository or provider if the project has several.
- **To start in a particular project or section,** hover over its heading or focus it with the keyboard and click the `+`.
- **Return sends your prompt, files or both.** `Shift-Return` starts a new line. You can also [dictate the prompt](../guides/dictate-a-prompt.md).
- **To start without a prompt,** choose **Create empty workspace** while the composer is clear. The button disappears when you type, attach a file or start dictating. Return in an empty composer does nothing.
- **Escape leaves the draft for later.** The hub keeps the text and files. Roundhouse remembers the project, repository and provider for next time. Each fresh draft uses the available [starting model](chats/models-and-plan-mode.md#the-model-and-its-effort). A model you pick by hand and plan mode apply to this workspace alone.

The workspace appears in the sidebar as soon as you start it. You can write a follow-up while you wait. If you switch away, Roundhouse leaves you where you went when the workspace is ready.

## What a workspace gets

| | |
|---|---|
| **A worktree** | In the [Local storage folder](../guides/choose-local-storage.md) under `workspaces/` by default, on a new branch from the repository's default branch, fetched first. An agent can [choose another starting point](../concepts/orchestration.md#choose-where-a-workspace-starts) |
| **A name** | Such as `euston`: its directory, and the folder its branches go in, so it starts on `euston/start`. One you don't choose is a railway station's, with a number, such as `euston-2`, when git or a workspace made at the same moment already has it |
| **Ten ports** | The first is `CONDUCTOR_PORT` |
| **A first chat** | Opens with your first prompt, or blank if you started empty |

## Where a workspace is

Rest the pointer on a workspace's name in its header for a card that says where it is:

- **Its warnings,** first, while it has any, with what to do about each. A warning's sign after the name says there are some.
- **The path of its worktree,** with a button that copies it.
- **The version its agents run on, while it's another than the hub's,** and where they run.
- **Its ten ports.**
- **Its ID.** Hover over **Copy link** to see the full ID. Click to [copy a link to the workspace](../guides/link-to-a-workspace.md).

![The card a workspace's name opens](../../spec/screens/workspace-card.png)

A workspace warns when GitHub shows the project’s account no repository where the workspace's pull requests are, as [Troubleshooting](../help/troubleshooting.md#the-pull-requests-bar-says-it-cant-see-the-pull-request) says.

![The card a workspace's name opens, with a warning that Roundhouse can't see the repository](../../spec/screens/workspace-card-warning.png)

## Setup

Setup runs in the background once the worktree exists.

1. It copies the ignored files that match `.worktreeinclude`, or `file_include_globs`, or `.env*`.
2. It runs the repository's `setup` script.

- **A prompt sent meanwhile is recorded at once,** and delivered when setup finishes.
- **View log** beside **Running setup…** in the chat shows the script's output.
- **Skip setup** stops the script. Once it has stopped, prompts waiting for setup are delivered. The agent may find things missing.
- **Setup failed** appears in the chat if the script returns an error. The agent still gets the waiting prompts. **Run again** retries setup without resending them.
- **Stopping a chat leaves setup running.** It withdraws only that chat's prompts.
- **Setup carries on if the hub restarts or loses its connection to the workspace's machine.** If the worker running the script goes too, the chat shows **Setup didn’t finish** with **Run again**. You'll see the same line if you skip setup.
- **Restoring a workspace runs it again.**

[Repository settings](repository-settings.md) says where the script and the patterns go.

## Names and titles

A workspace's name never changes. Its title is what the sidebar and the header show.

- **The workspace and its first chat share an initial title.** An [agent starting the workspace](../concepts/orchestration.md#name-delegated-work) can supply it.
- **Otherwise Roundhouse uses the opening prompt and its images.** A separate [level 1 call](../guides/keep-titles-up-to-date.md#which-model-sees-the-work) leaves the agent’s context intact. While it runs, the title is the prompt’s first line, cut at a word after 48 characters.
- **[Keep up to date](../guides/keep-titles-up-to-date.md)** lets the workspace title follow the work across chats.
- **A generated title is a few words in sentence case,** such as "Fix login redirect".
- **Rename… is in the menu a right-click on a workspace's row opens.** A title typed by hand is never replaced by a generated one nobody asked for.
- **Regenerate title** asks a level 1 model for a new title from the workspace’s prompts and images. It's in the same menu, and a button beside the title in the header.
- **A title is one line of at most 120 characters.**

![Renaming a workspace](../../spec/screens/rename.png)

## The sidebar's order

Open **Arrange workspaces** with the sliders below **Search**. Choose how to group your workspaces. Point at a row or focus it with the keyboard to see its project when the group includes several projects.

| Layout | What goes together |
|---|---|
| Project | Workspaces from the same project. This is how the sidebar starts |
| Status | **Needs you** for questions and approvals, **Working** for workspace creation, setup and running agents, then **Idle** for the rest |
| My sections | Workspaces you or an agent put together for a task, even across projects |
| Activity date | Your activity by day, newest first |

To show one project in any layout, click the funnel beside the sliders. Type part of a name and choose a project. Click the × beside the project name to show all projects again.

Right-click a workspace and choose **Pin workspace**, or drag it onto **Pinned** or a row there. It stays above the groups in every layout and keeps its project and section. The filter applies to pins too. **Pinned** appears as you drag the first workspace.

Choose **Unpin workspace** to return it to its group. You can also drag it onto its project, status or activity date. If the group is empty, its heading appears as you drag. In **My sections**, drop it on any section or **Unsorted** to unpin it and move it there.

Click the `+` below **Search** and choose **Add section**. Give it a name and optionally an icon. Saving opens **My sections**.

Drag a workspace into a section to move it there, or back to **Unsorted** to take it out. A workspace can be in one section at a time. Drag a section by its heading to move it with its workspaces, just like a project. Hold it near either end of the list to scroll. A section stays until you remove it. Right-click its heading to edit or remove it. Removing it returns its workspaces to **Unsorted**.

The hub keeps your pins and sections across devices. For each hub, this device remembers your layout, project filter, sort order, project order and which projects and sections you folded. You can use **My sections** on one hub and **Project** on another. You can choose **Last active** or **Oldest first** within each group except in **Activity date**.

- **Last active goes by what you did, not what agents did:** making the workspace, making a chat in it, sending a prompt, or answering a question. So workspaces at work stay where they are until you turn to one.
- **The order holds still while the pointer moves over the list,** and for a second and a half after it stops, so a row doesn't move out from under a click.
- **`Cmd-[` and `Cmd-]` go back to the workspace shown before, and forward again,** as a browser's Back and Forward do, however each was opened.
- **`Cmd-Option-Up` and `Cmd-Option-Down` move between workspaces** in the order shown, skipping folded groups.
- **Drag a project's row to move the project,** with its workspaces, among the others. Held near the top or bottom of the list, it scrolls the list on. The projects stay in that order once the app quits.
- **Click a project or section heading to collapse it,** which puts its workspaces away under it, and click it again to bring them back. Opening one of its workspaces, from Home for instance, brings them back too. It stays collapsed once the app quits.

## Archiving

With the checkout in place, archiving removes the worktree and keeps the branch, following it if the agent renamed it. If the checkout is missing, [restore the original folder or back up your files](../guides/archive-and-restore.md#if-the-project-folder-moved) first.

- **It asks before stopping work in a chat,** including a turn waiting for approval, background work and follows.
- **It refuses if there are uncommitted changes, or commits on no branch,** unless you say to go on, and so it does if git can't read what's in the worktree.
- **On temporary machines,** [push any commits you want to keep](../guides/archive-and-restore.md#what-it-keeps-and-what-goes) before you agree to discard work.
- **Ignored files go with the worktree,** such as `.env` and `node_modules`.
- **Its agents stop, then the repository's `archive` script runs,** unless the checkout is missing or the worktree is empty or gone. If the script fails, the workspace stays open unless you choose **Archive anyway**.
- **It carries on if the hub restarts,** once the script has ended if it was running.
- **It's done as soon as the worktree is out of the way,** and the files are deleted after, so it doesn't wait for a build's output to be deleted.

Archive is on a workspace's row in the sidebar and on Home, in the row's right-click menu, on `Cmd-Shift-A` and File > Archive Workspace, and on the pull request's bar once the pull request is merged or closed.

You can also [ask the agent to archive its workspace](../guides/archive-and-restore.md#ask-the-agent-to-archive-its-workspace) at the end of its turn.

## Restoring

Choose an archived workspace on Home or in the [palette](../guides/search.md) to read its chats while it stays archived. To bring it back, choose **Restore workspace** under its chats, or **Restore** at the end of its row on Home or in the row's right-click menu. Roundhouse makes the worktree again from its branch and runs setup again.

## Home

Home, at the top of the sidebar, starts with **Showing all**, so the list includes archived workspaces across all projects. When you return to Home, it keeps your search, filters and sort order.

- **A row is a workspace:** its mark, its title, how many lines it has added and removed, its project, and a button to archive it or bring it back.
- **A right-click on a row opens the menu it has in the sidebar.** An archived workspace's has **Restore** and **Copy link**.
- **The search matches a workspace's title or its branch.**
- **Filter the list** by project or choose **Hiding archived** or **Only archived**.
- **Sort** by last active, by when each workspace was made, or by title, which the menu calls `Name`.

![Every workspace, on Home](../../spec/screens/home.png)
