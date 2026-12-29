# Find out why a chat stopped

If a chat stops answering, you can see how far your prompt got and what happened next. Roundhouse keeps these details as you work. You can look back after restarting the agent or replacing its workspace’s worker.

If you see **This chat is disconnected** under the chat header, Roundhouse has already tried to reconnect three times. Choose **Retry** to catch up. Your draft stays in place. Retry leaves the agent running and sends no messages.

## Look beside the message

In the desktop app, press `Cmd-Shift-D` in the chat. On Windows and Linux, press `Ctrl-Shift-D`. You can also run **Show or hide chat diagnostics** from the [palette](search.md). **Diagnostics** shows extra lines between the messages in this chat and keeps your place. Press the same keys again or choose **Hide** to return to the usual view.

Open a line to see which part of Roundhouse reported it and which run of the agent it belongs to. Find skips diagnostic lines. Showing or hiding them keeps your current match.

Choose **Copy details** to share an event and its reference. For example, you can point another agent to the exact request that failed. Diagnostic details leave out credentials, command text and tool output.

You can see how Roundhouse [named a chat](keep-titles-up-to-date.md#find-out-why-a-chat-title-stayed-the-same). **Initial title** means the starting chat supplied the title, so Roundhouse skipped the first model call. If you keep titles up to date, you can also see what happened after each turn.

## Ask an agent to investigate

Ask in the affected chat or another chat on the same hub. For another chat, include a link to the one you want to investigate. It can be closed or in an archived workspace.

```prompt
Check the diagnostics for this chat. Did my last prompt reach the agent? What changed between the last successful turn and the first failure?
```

The agent can read the events the hub recorded, even when your desktop hides them. It can also check the worker’s connection without contacting the worker. A worker can stay connected after an agent exits.

If a chat seems slow, ask how much CPU and memory the agent, its workspace’s worker and the hub are using. Roundhouse measures each process separately about once a second. A build or test the agent started runs separately and won’t count toward the agent’s usage.

One fully busy CPU core counts as 100%. A process using several cores can exceed 100%. CPU usage needs two readings from the same process, so you may see memory first after a restart.

The agent can tell you when each reading was taken and when it reached the hub. It can flag old readings, uncertain times when clocks disagree and missing readings.

Ask for the timeline around a failure to see the prompt, the steps it went through and the agent’s reply in order. If you only need the events, ask for diagnostics without the messages.

For example, a request can fail just after the agent's access expires. Ask whether the agent requested new access, whether the hub supplied it and whether the credential command delivered it. The timing alone can't tell you why the request failed.

The time beside each line is when the hub recorded it. Open the line to see when the worker or hub first observed it. The two clocks can differ. **Replayed** means the worker sent a buffered event on reconnect. A replayed success could have happened before the failure you’re investigating.

Some agents can report a request for access but can’t confirm delivery. A missing report leaves the answer unknown. Roundhouse can report zero requests only when the agent tracked them throughout the run.

## Look back across the hub

An agent can query [measurements and device events](../reference/where-data-is-kept.md) from every project on the same hub. Give it a time and time zone. For example, ask which processes used the most CPU or memory when a chat slowed down, or whether speech recognition stalled during a recording on your phone.

The agent can look up what Roundhouse measures even before the hub receives a reading. An empty result can mean the device hasn’t sent the data yet, the hub has already removed it or the event never happened. Ask the agent to check for gaps.
