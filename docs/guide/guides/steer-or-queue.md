# Steer or queue while it works

You don't have to wait for an agent to finish before saying more. A prompt sent while it works either steers it now, or waits its turn.

| Key | What it does |
|---|---|
| `Enter` | Steers: the agent reads the prompt at its next chance |
| `Cmd-Enter` | Queues: the prompt is sent as a new turn once the agent finishes |
| `Cmd-.` | Stops the agent's turn |

With the agent idle, both keys just send.

To steer, keep the same agent, model and speed. With Claude Code you can change effort before pressing `Enter`. Claude uses the new effort on its next request to the model and keeps it for later turns.

If the agent can’t apply your choice yet, `Enter` leaves your draft in the composer. Wait for the agent to read any earlier prompt or press `Cmd-Enter` to queue yours for the next turn.

In a Codex chat, send [`/goal`](set-a-goal.md) directly. Queued prompts can run while a goal is open. Pausing a goal leaves the queue alone. Stopping the turn pauses the goal and holds the queue.

## Steer

Type and press `Enter` while the agent works. It reads the prompt at its next chance, such as when a running tool finishes, and takes it into what it's doing.

Until then the prompt shows faint at the end of the chat, so it's plain the agent hasn't seen it.

![A prompt sent while a tool runs, waiting for the agent](../../spec/screens/steered.png)

Use it to correct course: "use the existing helper", or "skip the migration for now".

## Queue

Press `Cmd-Enter` to hold a prompt for when the agent finishes. Each queued prompt is its own turn, sent in order, so it can't fold into work it wasn't meant for.

Each prompt keeps the choice visible when you queued it. For example, you can queue an implementation for Codex, then [choose Claude Code](switch-agents.md) and queue a review. Changing the picker again leaves both prompts alone.

Each prompt keeps the settings you queued it with. Above the composer, a model label marks any prompt whose agent, model, effort or speed differs from your current choice. Point at a prompt to see its buttons.

- **Edit the text in place.** Attached files appear above the text and stay with the prompt. You can paste [workspace links](link-to-a-workspace.md) and [dictate](dictate-a-prompt.md) here too. Click **Save** or press `Enter` to keep the change. **Cancel** leaves the prompt as it was. Escape cancels dictation first, then the edit.
- **Take it out.**
- **Send it now** with the arrow. If the agent can’t steer with that choice, the prompt stays in the queue.

![Three prompts queued while the agent writes](../../spec/screens/queued.png)

The hub keeps the queue, so it's sent with the app closed. Queue the next three steps, quit, and come back to them done.

## Stop

`Cmd-.`, or the Stop button, stops the agent's turn. The chat stays usable.

Stopping means stopping:

- **A steered prompt the agent hasn't read is dropped,** and says so, including one still waiting for setup or for the agent's machine.
- **The queue holds,** rather than sending its next prompt. It says it's waiting.

To go on, send any prompt, or press the arrow on a queued one. The rest of the queue follows once that turn ends.

![The queue held after a stop](../../spec/screens/queue-held.png)

[Prompts and the queue](../reference/chats/prompts-and-the-queue.md) has every rule.
