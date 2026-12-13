# Set a goal

Give Codex an outcome it can check. It keeps working across turns until it reaches the goal, needs your help, hits a limit or you pause it.

## Start a goal

In a Codex chat, leave Plan mode and type `/goal` followed by what you want done and how to check it. Send it when you're ready for work to start.

```prompt
/goal Show PR status at both sidebar widths without covering the branch name.
```

The goal stays above the composer. If Codex sets a goal, it appears there too. A chat has one goal at a time. Clear it before setting another. Send files in a separate prompt.

![The goal stays above the task list and queued prompts](../../spec/screens/goal-steps.png)

You can set a token budget before you send, or change it while you work. A budget you apply to a draft stays with it when you switch chats or devices. Codex can finish a request that takes it past the budget. Raising the budget keeps the tokens already used. To remove the limit, empty the budget field and choose **Apply**.

## Follow the work

Open the goal or type `/goal` on its own to read the full objective, see how much time and how many tokens Codex has used, or change the budget.

[Steer](steer-or-queue.md#steer) to correct course while Codex works. [Queue](steer-or-queue.md#queue) a prompt to send it in a separate turn. The next queued prompt goes through when the chat is ready, even if the goal is still open.

When Codex reports **Goal met**, you can check the total time and tokens used, then dismiss the summary.

## Pause or stop

- **Pause** lets the current turn finish and prevents Codex from starting another for the goal. Queued prompts can still run.
- **Stop** or `Cmd-.` ends the current turn as well. The goal pauses and queued prompts wait.
- **Resume** lets Codex pick up the goal again. If it's blocked, give it what it needs first. If it reached the budget, raise it first.
- **Clear goal** removes the objective. A turn already in progress can finish. The queue stays as it was.

Switching to Plan mode pauses an active goal. Leave Plan mode to resume it. If the Codex process stops, Roundhouse pauses any unfinished active goal before reopening the chat.

Quitting the app leaves the [hub](../concepts/the-hub.md) running. Pause the goal before you leave if you want Codex to wait.
