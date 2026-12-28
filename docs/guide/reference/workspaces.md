# Workspaces

Making a workspace, its setup, its name and title, and archiving it. [Workspaces, projects and chats](../concepts/workspaces.md) says what a workspace is.

## The new-workspace dialog

`Cmd-N`, New Workspace in the File menu, `Create` in the sidebar and on Home, and the `+` beside a project or section all open it. Hover over the heading or focus it with the keyboard to reveal the `+`.

![The new-workspace dialog, opened over a workspace](../../spec/screens/new-workspace.png)

- **It holds the project, the first prompt, the agent, the model and its effort, plan mode, and files to go with the prompt.**
- **Return presses Create,** and `Shift-Return` starts a new line.
- **Create with nothing typed makes the workspace and sends nothing.**
- **The prompt supports dictation,** with the microphone beside Create or by holding Space or `Option-Space` while the prompt has focus. See [Dictate a prompt](../guides/dictate-a-prompt.md).
- **While dictating, Return finishes the words before creating.** Finish dictation to bring back Create and the other controls.
- **Creating closes the dialog,** and the sidebar shows the workspace being made, since it fetches first.
- **The new workspace is selected once it's made,** unless you went somewhere else meanwhile.
- **The project, repository and provider stay as chosen for the next workspace.** Each fresh dialog checks which [starting model](chats/models-and-plan-mode.md#the-model-and-its-effort) is available. A model you pick by hand and plan mode apply to this workspace alone.
- **Closing the dialog keeps what's in it.** The hub keeps it, files and all, until the workspace is made.
- **A workspace that can't be made puts what was typed back in the dialog,** and a prompt that can't be sent goes to the new chat's composer.

The sidebar’s `Create` and `Cmd-N` start with the project you filtered to, or the current project. A project’s `+` selects that project. A section’s `+` puts the new workspace in that section. Check the project in the dialog before you create it.

## What a workspace gets

| | |
|---|---|
| **A worktree** | In the [Local storage folder](../guides/choose-local-storage.md) under `workspaces/` by default, on a new branch from the repository's default branch, fetched first |
| **A name** | Such as `euston`: its directory, and the folder its branches go in, so it starts on `euston/start`. One you don't choose is a railway station's, with a number, such as `euston-2`, when git or a workspace made at the same moment already has it |
| **Ten ports** | The first is `CONDUCTOR_PORT` |
| **A first chat** | Which takes the prompt from the dialog |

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
- **Skip setup**, above the composer, stops the script. Once it has stopped, prompts waiting for setup are delivered. The agent may find things missing.
- **A failure warns, and never blocks.** Waiting prompts are delivered, and each chat says once that setup didn't finish.
- **Stopping a chat leaves setup running.** It withdraws only that chat's prompts.
- **Setup carries on if the hub restarts or loses its connection to the workspace's machine.** If the worker running the script goes too, the line above the composer says `Setup didn't finish`, with **Run again**.
- **Restoring a workspace runs it again.**

[Repository settings](repository-settings.md) says where the script and the patterns go.

## Names and titles

A workspace's name never changes. Its title is what the sidebar and the header show.

- **A title is written from the first prompt,** and its images, by a small model in a one-off call. It costs the agent no context.
- **Until it arrives, the title is the prompt's first line,** cut at a word after 48 characters.
- **A generated title is a few words in sentence case,** such as "Fix login redirect".
- **Rename… is in the menu a right-click on a workspace's row opens.** A title typed by hand is never replaced by a generated one nobody asked for.
- **Regenerate title asks for a new one from everything asked in the workspace,** since the work can move on from its first prompt. It's in the same menu, and a button beside the title in the header.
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

Choose an archived workspace on Home or in the [palette](../guides/search.md) to read its chats while it stays archived. To bring it back, choose **Restore workspace** under its chats or **Restore** at the end of its row on Home. Roundhouse makes the worktree again from its branch and runs setup again.

## Home

Home, at the top of the sidebar, starts with **Showing all**, so the list includes archived workspaces across all projects. When you return to Home, it keeps your search, filters and sort order.

- **A row is a workspace:** its mark, its title, how many lines it has added and removed, its project, and a button to archive it or bring it back.
- **The search matches a workspace's title or its branch.**
- **Filter the list** by project or choose **Hiding archived** or **Only archived**.
- **Sort** by last active, by when each workspace was made, or by title, which the menu calls `Name`.

![Every workspace, on Home](../../spec/screens/home.png)
