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
- **Close each prompt, approval and run once.** Keep [uncertain delivery](../decisions/prompt-delivery.md) distinct from refusal. Clients wait for the hub to report the outcome.
- **Acknowledge only durable progress.** [Commit the worker's cursor](../../crates/hub/src/store/scheduling/reporting.rs) with the event and its effects in one transaction. On reconnect, skip positions already committed for that source. A replacement worker starts a new sequence.
- **Store everything needed to render an event before recording it.** Capture linked images as attachments so the transcript survives file changes, worker loss and archival.

## Reading a log

A notice tells a reader to check again. Starting a turn can clear Retry [without advancing the log](../../crates/hub/src/server/readers/tests/waiting.rs). Readers proceed independently, so a slow reader delays nobody else.

Keep events in order by `seq` or `place`. On reconnect, resume at the next position and discard duplicates.

See [the transcript](transcript.md) for what each row needs from the hub.
