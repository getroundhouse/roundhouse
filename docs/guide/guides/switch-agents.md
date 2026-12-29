# Switch agents in a chat

Ask Claude Code to plan a change and Codex to implement it in the same chat. You keep the transcript, your draft, attachments and the link to the chat. Both agents work on the same files and branch.

## Choose who answers next

1. On desktop, click the model name below your draft and choose **Models**. You can do this while the current agent works.
2. Search by agent name. Choose a model, set its effort and speed where available, then select **Use in chat**. You can also [choose by level](choose-a-model.md#use-another-model-at-the-same-level).
3. Send your prompt. If a turn is in progress or a [goal](set-a-goal.md) is unfinished, press `Cmd-Enter` to [queue it](steer-or-queue.md#queue). You can queue work for several agents in the same chat.

The switch happens when the new agent takes its turn. Until then the current agent keeps working. If it needs an answer, answer it or stop the turn. A switch also waits for background work to finish. If the queue is held, use the arrow on a prompt to send it once the chat is idle.

If [Plan mode](../reference/chats/models-and-plan-mode.md#plan-mode) was on, it stays on. Leave it with `Shift-Tab` when you're ready for the agent to make changes.

A line in the chat shows where you switched. For example, after Claude Code finishes a plan, you could send this to Codex.

```prompt
Implement the retry plan above. Keep the existing timeout.
```

## What the new agent sees

With your next prompt, Roundhouse shares the conversation with the new agent and its model provider. Your prompts, the agent’s final replies, proposed plans and your answers to questions and proposals take priority. If there’s room, Roundhouse adds recent tool calls and their results. Antigravity receives the history as text.

If a command printed a secret, the new provider could receive it too. Open a separate chat to keep that output out of the new conversation.

Each switch starts a fresh conversation for the agent, even when you switch back. If Claude Code plans a change and Codex implements it, Claude Code can review what Codex did when you switch back. Each prompt keeps the model, effort and speed you chose when you sent or queued it.

With [Keep up to date](keep-titles-up-to-date.md#which-model-sees-the-work) on, the new agent’s title model can also receive the chat’s latest summary and excerpts from up to five recent turns. When you switch back to Claude Code, its title check can pick up where Codex left off.

The full transcript stays in the chat. If the conversation is too long, Roundhouse keeps the most recent exchanges and may shorten long messages. An early decision or the contents of an attachment can be missing. You can ask the agent to look up an earlier exchange, repeat a constraint or attach a file again.

To start with the same files and a separate conversation, open a new chat with the `+` beside the chat tabs.
