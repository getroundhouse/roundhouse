# Choose a model for your work

On desktop, choose a level for the work ahead or pick an agent, model, effort and speed. You can change your mind as the task evolves.

## Start a workspace

A new workspace starts at **level 4** unless you [choose a different starting level](customize-model-levels.md#choose-a-starting-level). Write your prompt and press Return to use the model shown. If none is available, pick another level or model before creating the workspace. The first chat keeps your choice. The next workspace returns to your starting level.

## Choose by level

Each level lists combinations of agent, model and effort in priority order. When you choose a level, Roundhouse uses the first available combination. The composer shows which model will answer.

Choose a lower level for a straightforward edit. For a change where a mistake would be hard to spot, try a higher one. In a chat, point at the number to the right of the model name to expand the scale. Click a number or press `Cmd` and that number on Mac. Use `Ctrl` on Windows or Linux.

Press `Cmd-Option-Left` or `Cmd-Option-Right` on Mac to move down or up one available level. On Windows or Linux, use `Ctrl-Alt-Left` or `Ctrl-Alt-Right`. The scale opens briefly as you move. The shortcuts skip unavailable levels and stop at either end.

The button beside the numbers shows the model and effort. It also shows the speed when it differs from Standard.

To undo a model change before sending, press `Cmd-Escape` on Mac or `Ctrl-0` on Windows or Linux. In a chat, this restores the agent, model, effort and speed the chat is using. In a new workspace, it returns to your starting level. Your draft and queued prompts stay as they are.

## Use another model at the same level

Click the model button and choose **Levels**. **Level defaults** shows your first choice for each level. Click a level on the left to see its models in order of preference. If your first choice is unavailable, **First available** marks the model you’ll get by clicking that number in the composer.

Click a model on the right to use it without changing the order. The checkmark shows which model is in the composer.

Suppose Astra High is your first choice at level 4. Choose Fable Medium from the same level in the picker to use it in this chat. You stay at 4. Click **4** in the composer to switch back to Astra High when it’s available.

## Find a model

Click the model button or press `Cmd-J` on Mac or `Ctrl-J` on Windows or Linux. Type a model name to search all your agents, including models outside your scale. If two agents offer Opus, you’ll see a row for each one. Type an agent name to narrow the list.

Choose a row to see its efforts. The numbers beside them show where each effort sits on your scale. You can also include an effort in the search. For example, type **opus max** to highlight Opus at Max. Use Up and Down to move through the matches. Tab moves between the results, effort and speed when those choices are available.

The composer shows your current choice until you apply the new one. Press Return to use the highlighted choice and keep your draft. Escape clears your search. Press Escape again to close the picker.

## Choose a model directly

Select **Models** to start from your current choice. Pick a model and agent on the left. Choose the effort and speed on the right. Speeds depend on the model and account. Use **All agents** to narrow the list to one agent. Select **Use in chat** or **Use in workspace** to keep your changes.

Choose **Opus** to follow the version Claude Code uses. Point at **Opus** in the picker to see the version Claude Code currently reports. Choose **Opus 5.6** to keep using that version.

In a chat, a choice outside the scale shows a dash in place of the number. Point at the dash to expand the scale and choose a level. A new workspace shows all the numbers with none selected. In either composer, the right arrow shortcut starts at the lowest available level and the left arrow shortcut starts at the highest. The picker opens in **Models**. Changing only speed keeps the level.

## Change effort while Claude Code works

Keep the same model and speed, choose a different effort and press `Enter` to [steer](steer-or-queue.md#steer). The new effort applies from Claude’s next request to the model. To leave the current turn alone, press `Cmd-Enter` instead.

## Queue work for another model

While the agent works, choose another model and press `Cmd-Enter` to [queue a prompt](steer-or-queue.md#queue) for it. The hint above your draft names the current model and the one you chose. The agent keeps its current settings until the new prompt runs, even if it starts another turn for a goal. Each queued prompt shows the model it will use. Choosing another model leaves earlier prompts alone.

For example, ask Codex to plan a change. Choose Claude Code and queue “Implement the plan.” Choose Codex again and queue “Review the diff.” Each agent sees recent exchanges from the same chat. When you switch back, the agent starts a fresh conversation. Repeat any important details from early in a long chat.
