# Steer or queue while it works

You don't have to wait for an agent to finish before saying more. A prompt sent while it works either steers it now, or waits its turn.

| Key | What it does |
|---|---|
| `Enter` | Steers: the agent reads the prompt at its next chance |
| `Cmd-Enter` | Queues: the prompt is sent as a new turn once the agent finishes |
| `Cmd-.` | During a turn, stops the agent, its background work and its follows |

With the agent idle, both keys just send.

To steer, keep the same agent, model and speed. With Claude Code you can change effort before pressing `Enter`. Claude uses the new effort on its next request to the model and keeps it for later turns.

If you pick another model or a speed the turn can’t change to, `Enter` still sends. Your prompt waits for the turn to end, then uses your choice. To [switch agents](switch-agents.md) during a turn, press `Cmd-Enter`. `Enter` leaves that draft in the composer.

In a Codex chat, send [`/goal`](set-a-goal.md) directly. Queued prompts wait until the goal is met or cleared. You can still steer.

## Steer

Type and press `Enter` while the agent works. It reads the prompt at its next chance, such as when a running tool finishes, and takes it into what it's doing.

Until then the prompt shows faint at the end of the chat, so it's plain the agent hasn't seen it. If something holds it up, such as setup or a machine that can't be reached, the prompt says what it's waiting for.

![A prompt sent while a tool runs, waiting for the agent](../../spec/screens/steered.png)

Use it to correct course: "use the existing helper", or "skip the migration for now".

## Queue

Press `Cmd-Enter` to hold a prompt for when the agent finishes. Each queued prompt is its own turn, sent in order, so it can't fold into work it wasn't meant for.

Each prompt keeps the choice visible when you queued it. For example, you can queue an implementation for Codex, then [choose Claude Code](switch-agents.md) and queue a review. Changing the picker again leaves both prompts alone.

Each prompt keeps the settings you queued it with. Above the composer, a model label marks any prompt whose agent, model, effort or speed differs from your current choice. Point at a prompt to see its buttons.

- **Edit the text in place.** Attached files appear above the text and stay with the prompt. You can paste [workspace links](link-to-a-workspace.md) and [dictate](dictate-a-prompt.md) here too. Click **Save** or press `Enter` to keep the change. **Cancel** leaves the prompt as it was. Escape cancels dictation first, then the edit.
- **Take it out.**
- **Send it now** with the arrow. It steers if it can. Otherwise it goes next, ahead of the rest of the queue. One for another agent stays in the queue until the chat is idle.

![Three prompts queued while the agent writes](../../spec/screens/queued.png)

The hub keeps the queue, so it's sent with the app closed. Queue the next three steps, quit, and come back to them done.

## Stop

During a turn, press `Cmd-.` or click **Stop** to end the turn, the agent's background work and the chat's follows. Other chats carry on. Between turns, `Cmd-.` does nothing.

- **A prompt the agent hasn't read is withdrawn,** including one still waiting for setup or for the agent's machine. It stays in the chat and says so.
- **Setup carries on.** To end it and send what's waiting instead, [skip setup](../get-started/set-up-your-repository.md#skip-setup).
- **The queue holds,** rather than sending its next prompt. It says why.

While the chat is stopping, **Stop** is disabled. You can queue a prompt but not send one.

Once the agent’s machine receives the request, Roundhouse gives a running agent up to five seconds to stop its work. If needed, Roundhouse ends the agent’s process and waits up to five more seconds to confirm it exited. Reaching the machine or starting the agent can take longer.

If Roundhouse can’t confirm the stop, the agent may still be working. Press **Stop** to try again.

To go on, send any prompt, or press the arrow on a queued one. The rest of the queue follows once that turn ends.

## Send one again

If a prompt never reached the agent, or Roundhouse couldn't confirm that it did, the prompt says which. Click **Edit and resend** to copy its text and files into the composer. If delivery wasn't confirmed, the agent may have read the first one, so check what it did before you send another.

![The queue held after a stop](../../spec/screens/queue-held.png)

[Prompts and the queue](../reference/chats/prompts-and-the-queue.md) has every rule.
