# Hand a task to an agent

Make a workspace, say what to work on, and the agent starts at once.

## Make the workspace

1. Press `Cmd-N`, or click the `+` beside a project in the sidebar. `Create`, at the top of the sidebar and on Home, does the same.
2. Check the project above the composer. Say what to work on.
3. Press Return. Your prompt moves into the chat and the new workspace appears in the sidebar. You can keep writing or switch to another workspace while Roundhouse sets it up.

![A first prompt and an image ready to send](../../spec/screens/new-workspace-written.png)

`Shift-Return` starts a new line. To make a workspace without sending anything, choose **Create empty workspace** before you start writing or attach files.

## What you can set first

- **The project.** Click its name above the composer to choose another. For a [project with several repositories](../concepts/projects.md#multi-repo-projects), choose the one to work in.
- **Files.** Paste a screenshot, drop files on the composer or choose them from its `+` menu.
- **The model.** A new workspace uses your [starting level](customize-model-levels.md#choose-a-starting-level), initially 4. [Choose another level or model](choose-a-model.md) to use it in the first chat without changing that default.
- **Plan mode.** `Shift-Tab`, or the `+`'s menu, has the agent plan and ask before it changes anything.

![The first prompt with plan mode on](../../spec/screens/new-workspace-planning.png)

## You don't have to wait for setup

A new worktree runs the repository's [setup script](../get-started/set-up-your-repository.md) in the background. A prompt sent meanwhile is recorded at once, and reaches the agent when setup finishes.

## Pick up where you left off

- Press Escape to leave **New workspace**. Open it again to return to your draft and files.
- If Roundhouse can’t make the workspace, try again in **New workspace**.
- If the workspace is ready but the first prompt didn’t send, try again in its chat. If the files couldn’t transfer, the original draft and files stay in **New workspace**.

## Hand over more in the same workspace

`Cmd-T` starts another chat in the workspace showing, with another agent in the same worktree. Use one for a side question, or for a second opinion on the first agent's work.

For work that should be its own pull request, make another workspace. You can start another while one is still being made.
