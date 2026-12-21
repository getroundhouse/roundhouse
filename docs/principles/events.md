# Events

## What an event is

**The hub alone writes the session log.** Each `SessionEvent` has a `seq` within the session and a `place` among events from the same agent or subagent. Neither sequence has gaps. The `run` field identifies the launch, except for hub-generated events and events predating run IDs.

If only the latest value matters, use a [record](records.md), [observation](observations.md) or [live snapshot](live-snapshots.md). Context usage is an observation. A retry in progress belongs in the live reply.

Only a migration may rewrite recorded events. Preserve both positions, finish migrating before answering a hello and have clients reread the log when the hub build changes.

Keep historical events of kinds adapters no longer emit. Translate incoming events from older workers to the current form, even when that means handling a report outside the log. *Unconfirmed.*

## Recording one

- **Show prompts and approvals as pending until recorded.** Save changes to a running agent's model, effort or approval mode only after it accepts them.
- **Record every event the adapter emits.** Clients decide what to display. For Find in a chat, the hub counts matches in transcript order. Clients use the same text rules to highlight them.
- **Add facts only the hub knows at recording time**, including the start time on a turn's closing event and whether a request failure repeats the last. *Unconfirmed.*
- **Close each prompt, approval and run exactly once.** The adapter reports how it ended. If the agent can't, the hub records the outcome. Clients never infer it from later events. *Unconfirmed.*
- **Store everything needed to render an event before recording it.** Capture linked images as attachments so the transcript survives file changes, worker loss and archival.

## Reading a log

A live notice only signals that the log advanced. Subscribers read the log at their own pace, so a slow reader delays nobody else.

Keep events in order by `seq` or `place`. On reconnect, resume at the next position and discard duplicates.

Clients hold a window of a long session. Send whole-session queries to the hub, which reads only the event kinds and fields needed to answer them.
