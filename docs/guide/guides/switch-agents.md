# Switch agents in a chat

Ask Claude Code to plan a change and Codex to implement it in the same chat. You keep the transcript, your draft, attachments and the link to the chat. Both agents work on the same files and branch.

## Choose who answers next

1. Wait for the turn and any background work to finish. If the agent is waiting for an answer, answer it or stop the turn. Let [queued prompts](steer-or-queue.md#queue) run or take them out first.
2. On desktop, click the model name below your draft. Choose who answers next under **Agent**. **Model** and **Effort** update to show that agent’s choices.
3. The picker stays open so you can adjust the model and effort. If there are more than six models, scroll the **Model** column to see the rest.

If the agent quits unexpectedly or fails to start, you can switch as soon as work has stopped and the queue is empty. Resend any prompt the agent didn’t take.

If [Plan mode](../reference/chats/models-and-plan-mode.md#plan-mode) was on, it stays on. Leave it with `Shift-Tab` when you're ready for the agent to make changes.

A line in the chat shows where you switched. The new agent waits for your next prompt.

```prompt
Implement the retry plan above. Keep the existing timeout.
```

## What the new agent sees

With your next prompt, Roundhouse shares recent chat history with the new agent and its model provider. That can include your prompts, replies and tool results. Antigravity receives the history as text. If a command printed a secret, the new provider could receive it too. Open a separate chat to keep that output out of the new conversation.

Each switch starts a fresh conversation for the agent, even when you switch back. If Claude Code plans a change and Codex implements it, Claude Code can review what Codex did when you switch back. Each agent starts with its default model and effort.

The full transcript stays in the chat. In a long chat, an early decision can fall outside what the new agent receives. You can ask it to look up an earlier exchange, or repeat a constraint in your prompt.

To start with the same files and a separate conversation, open a new chat with the `+` beside the chat tabs.
