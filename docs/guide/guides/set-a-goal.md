# Set a goal

Give Codex an outcome it can check. It keeps working across turns until it reaches the goal, needs your help, hits a limit or you pause it.

## Start a goal

In a Codex chat, leave Plan mode and type `/goal` followed by what you want done and how to check it. Send it when you're ready for work to start.

```prompt
/goal Show PR status at both sidebar widths without covering the branch name.
```

A running goal stays above the composer. If Codex sets a goal, it appears there too. A chat has one goal at a time. To replace an unfinished goal, clear it first. Send files in a separate prompt.

![The goal stays above the task list and queued prompts](../../spec/screens/goal-steps.png)

## Follow the work

Open the goal or type `/goal` on its own to read the full objective and see how much time and how many tokens Codex has used. If Codex reports a token budget, it appears beside the usage. The last request can take Codex past that limit.

[Steer](steer-or-queue.md#steer) to correct course while Codex works. [Queue](steer-or-queue.md#queue) a prompt to send it in a separate turn. The next queued prompt goes through when the chat is ready, even if the goal is still open.

When Codex needs your help, **Goal blocked** appears below the reply that explains what it needs. Give Codex what it needs, then choose **Resume goal**.

![A blocked goal below the reply, with Clear goal and Resume goal](../../spec/screens/goal-blocked.png)

After you resume or clear the goal, **Goal was blocked** stays under that reply. Open the line to see the objective and usage when work stopped. Each block leaves its own line. [Find](../reference/chats/finding-tabs-and-closing.md#finding-text) opens the line when the objective matches.

If you scroll away, you can **Clear goal** or **Resume goal** above the composer without losing your place. Choose the arrow to jump back to the card and its reply. Your draft stays in the composer.

![The arrow, Clear goal and Resume goal above the composer](../../spec/screens/goal-review.png)

Until Roundhouse can locate the reply, the chevron opens the goal above the composer. Close it to return to the compact row.

When Codex reports **Goal met**, the objective, time and tokens used stay in the transcript below the final reply. You can start another goal right away with `/goal`.

![A completed goal below the final reply](../../spec/screens/goal-met.png)

## Pause or stop

- **Pause** lets the current turn finish and prevents Codex from starting another for the goal. Queued prompts can still run.
- **Stop** or `Cmd-.` ends the current turn as well. The goal pauses and queued prompts wait.
- **Resume** lets Codex pick up the goal again. If it's blocked, give it what it needs first. Resume is unavailable while the goal is over budget.
- **Clear goal** removes the current goal and keeps its history. A turn already in progress can finish. The queue stays as it was.

Switching to Plan mode pauses an active goal. Leave Plan mode to resume it. If the Codex process stops, Roundhouse pauses any unfinished active goal before reopening the chat.

**Retry** keeps the goal. [Retry with fresh context](restart-with-fresh-context.md) starts a new conversation without the goal or its token budget.

Quitting the app leaves the [hub](../concepts/the-hub.md) running. Pause the goal before you leave if you want Codex to wait.
