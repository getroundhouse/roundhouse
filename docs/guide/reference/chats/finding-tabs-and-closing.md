# Finding, tabs and closing

How to find your way around a long chat, and between chats.

## The outline

A chat has an outline at its right: a short tick for each prompt, top to bottom, with the one you're reading in white.

- **Rest the pointer on the ticks** for a numbered list of the prompts, with up to two lines of each.
- **Click a prompt** to put it at the bottom of the chat, with what came before it above.
- **A dot marks each compaction** and each retry that rebuilds context, in its place among the ticks.
- **A hollow tick marks a prompt from another chat,** matching its outlined bubble. In the list it stays numbered, with `From` and that chat's chip above the preview.
- **Follow updates, answered questions and proposal replies don't appear in the outline.**
- **It has every prompt, however long the chat,** including those too far back for the app to have loaded.

![The outline's list, open over its ticks](../../../spec/screens/outline-list.png)

A chat scrolled away from its end also shows a button at its bottom left, which scrolls back down to the end.

## Finding text

`Cmd-F` opens a bar at the top right of the chat. While the file tab shows a file's lines, or a diff's, it finds in those instead, as [The diff](../the-diff.md) says.

| Key | What it does |
|---|---|
| `Cmd-F` | Opens Find, or goes back to its bar |
| `Enter`, `Cmd-G` | The next match |
| `Shift-Enter`, `Cmd-Shift-G` | The match before |
| Escape | Closes the bar |

![Finding text in a chat](../../../spec/screens/finding.png)

- **What's typed is looked for as plain text, ignoring case.**
- **It finds what the chat shows:** your prompts, the agent's words and thinking, what calls were given and sent back, and what went wrong.
- Find skips [chat diagnostics](../../guides/chat-diagnostics.md), even when you show them.
- **Find counts matches in the whole chat**, such as `2 of 41`. A single character searches only the text already loaded. The count ends in `…` while Find is counting and `+` if it covers only part of the chat.
- **New replies leave your count and selection in place.** The chat keeps updating. Go to the next or previous match to include changes, even if the bar says `No matches`. Changing the search text starts a new count.
- **Going to a match opens the call or the thought it's in,** and scrolls it into view.
- **It doesn't search** the file tab, the subagent tab, the proposal tab, answered questions, or a compaction's summary.

## Titles

- **A chat is called Untitled until it has a title.**
- **The workspace and its first chat start with the same title.** An [agent starting a chat](../../concepts/orchestration.md#name-delegated-work) can supply a title. Otherwise Roundhouse generates one from the first prompt.
- **[Keep up to date](../../guides/keep-titles-up-to-date.md)** lets each tab follow its task while the workspace title covers the work across chats.
- **Right-click a tab and choose Rename…** to change it. A title typed by hand is never replaced by a generated one.

## Tabs

Every tab is the same width, with its mark and as much of its title as fits. The chat showing has a pale copper line under it.

![Three chats' tabs](../../../spec/screens/chat-tabs.png)

| Key | What it does |
|---|---|
| `Cmd-T` | A new chat |
| `Cmd-Shift-T` | A new terminal |
| `Cmd-W` | Closes the chat showing, or the file tab, subagent tab, proposal tab or terminal if that's showing |
| `Cmd-Shift-]`, `Cmd-Shift-[` | Move between tabs |
| `Ctrl-Tab`, `Ctrl-Shift-Tab` | Move between tabs too |

Click the `+` after the tabs and choose **New chat** or **New terminal**. Like `Cmd-T`, **New chat** keeps the agent, model and effort shown in the current chat’s picker. To [choose another agent](../../guides/switch-agents.md), click the model name in the new chat before sending your first prompt.

The file tab, the subagent tab and the proposal tab sit at the far left, before the chats, and the terminals come after them.

Right-clicking a tab also marks its chat read, or unread again.

While the chat's agent is running, the same menu has **Restart agent**. It stops the agent's CLI and starts it again on the same conversation, which then has the project's MCP servers as they are now, the chat's account and the [CLI version its worker uses](../../concepts/the-hub.md#agent-downloads). Use it for an agent that's stuck, or a chat you've moved to another account. If the agent is working, or has commands running in the background, it asks first, since restarting stops them. An agent that's idle restarts at once.

If the model keeps rejecting a request, you can [rebuild its context and retry](../../guides/rebuild-context-and-retry.md) from the error card to start a new conversation in the same tab.

![A tab's menu, with Restart agent under Rename…](../../../spec/screens/chat-menu-restart.png)

## Closing and reopening

- **Closing a chat stops its agent and keeps its history.** Roundhouse asks first if that could interrupt work: a turn, an approval, a prompt being sent, something in the background or a follow. It also asks if it can't reach a running agent to check. Prompts held in the queue don't count, and are still there if you reopen the chat.
- **Closing the last chat starts a new one,** rather than leaving nothing.
- **Closing a chat nothing was sent in deletes it,** so unused chats don't pile up.
- **A closed chat is reopened from the history button,** at the far end of the tabs, which lists closed chats, the most recently closed first.

![Two closed chats, in the history button's menu](../../../spec/screens/closed-chats.png)

The next prompt in a reopened chat resumes the agent's saved conversation.

## If the saved conversation is missing

When you reopen a chat or restart an agent, Roundhouse tries to resume the saved conversation. If the agent reports that it's gone, Roundhouse warns you and starts a new conversation with [recent chat history](../../guides/switch-agents.md#what-the-new-agent-sees). The full transcript stays in the chat. Repeat any important details from early in a long chat.

A temporary error leaves the saved conversation in place. Try again once the problem clears.
