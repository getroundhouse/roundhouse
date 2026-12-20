# Start a fresh conversation from the exchanges in the chat

**Status** Chosen by the owner.
**First recorded** 2026-12-18.

When someone switches agents, retries with fresh context or the agent loses its saved conversation, the hub reads the chat through a chosen point. It gives prompts, final replies, proposed plans and answers to questions and proposals first claim on the space available. Recent tool calls and their results can use what remains. A prompt belongs where the agent took it, so an answer queued during one turn and delivered in the next stays out of a copy through the first turn.

The same choice of chat and stopping point can supply a fork at a turn or a transcript attached to another chat. Those uses are *Not built*. A copy of the conversation says nothing about which version of the files a workspace holds.

## Which conversation receives a retry

**Retry** sends “Continue” in the saved conversation. **Retry with fresh context** sends it once, immediately, with the same agent, account and settings. The hub records that prompt and the change of conversation together. Two clients acting on the same failed request can start only one fresh conversation. An agent switch still waits for the person to write the next prompt.

A fresh conversation can help when the service rejects an item already in the saved conversation. Only a refusal that identifies an unsupported input item warrants a suggestion on the card. The arrow offers the same action for other failed requests, since a person may know more about the failure than the service says.

## Why use the chat

The hub can read the conversation even when the outgoing agent can't take another prompt. Each agent can receive it in the form it understands. An ordinary resume continues to use the agent's own saved conversation.

Reconstructing the context the model saw would depend on each agent's private files. Some agents compact without telling Roundhouse and some saved context is opaque. Asking a model to summarize the chat would add a request that can itself fail and could paraphrase a decision even when the original words fit.

The new agent can miss earlier exchanges in a long chat, attachments and work that never made it into a reply. The full transcript stays available in the original chat.
