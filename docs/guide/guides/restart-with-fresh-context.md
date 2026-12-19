# Restart with fresh context

When a model keeps refusing a request, even after you change your prompt, it may be rejecting something earlier in the conversation. You can give the same agent a fresh conversation in the same tab.

## Choose how to continue

**Retry** asks the agent to carry on in its saved conversation. Try it after a temporary outage or once a usage limit resets. [Restart agent](../reference/chats/finding-tabs-and-closing.md) also keeps the saved conversation.

> [!WARNING]
> If you have an unfinished [Codex goal](set-a-goal.md), save the objective before choosing **Retry with fresh context**. The goal and its token budget stay in the old conversation. You can set the goal again with `/goal` after the retry.

Choose the arrow beside **Retry** on the latest failed request and select **Retry with fresh context**. Roundhouse sends “Continue” once in a new conversation with the same agent. When the service reports an unsupported input item, you can also choose **Retry with fresh context** directly on the card.

Wait for background work and follows to finish. Send or remove [queued prompts](steer-or-queue.md) first. Restarting keeps your account, model, effort, approval mode, draft and files. It leaves any work the agent already did in place.

## What the agent remembers

The full transcript stays in the tab. A line marked **Restarted with fresh context** shows where the new conversation began. Roundhouse [shares the conversation](switch-agents.md#what-the-new-agent-sees) just as it does when you switch agents. Prompts, final replies, plans and answers come first. The agent may miss earlier decisions, attachments or work it did just before the failure.

If you want to start with no history at all, open a new chat in the same workspace.
