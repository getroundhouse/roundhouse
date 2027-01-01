# Point an agent to another workspace

On desktop, give an agent a link to the workspace whose chats or changes you want it to read. The workspaces can be in different [projects](../concepts/projects.md) on the same hub.

1. Right-click the workspace in the sidebar and choose **Copy link**. Your current chat stays open.
2. Paste the link where you want the workspace title to appear in your prompt.
3. Tell the agent what to look for and send the prompt.

You can paste the same link into a chat on an iPhone or iPad, a new workspace’s first prompt or a [queued prompt you’re editing](steer-or-queue.md#queue). It also works in answers to questions, feedback on tool requests, [proposal answers and notes](../reference/chats/what-a-chat-shows.md#proposals) and comments on files and diffs. Secret answers stay masked.

In this example, paste the link where you see “Fix the login redirect”.

```prompt
Check Fix the login redirect for tests we can reuse.
```

The chip shows the workspace’s current title. Backspace removes the whole chip. If the hub can’t find the workspace, the chip says **Workspace not found** and keeps the address until you replace it.

The agent gets the full link, which keeps working if you rename the workspace. To open the workspace yourself, click its title in the [sent prompt](../reference/chats/what-a-chat-shows.md#links-within-roundhouse).

To link to a project or a chat instead, right-click the project’s name in the sidebar or the chat’s tab and choose **Copy link**.

If you’re already in the workspace you want to link to, rest the pointer on its title at the top of the window. The last row of the card shows a shortened workspace ID. Hover over **Copy link** to see the full ID. Click it to copy the link, which includes the full ID in the form `roundhouse://workspace/<id>`.
