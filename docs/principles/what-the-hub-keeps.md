# What the hub keeps

**The hub keeps four kinds of application state.** Choose by what the fact means and [who owns it](state.md#owners). Ask the owner before adding a fifth kind.

| Kind | Question | Example | Where the hub keeps it |
|---|---|---|---|
| History | Will we need to know what happened and in what order? | A prompt was submitted | The database |
| Record | Does Roundhouse own the current value? | Which pull request the workspace is linked to | The database, or memory for the lifetime of a process |
| Observation | Are we reporting another owner's state? | Whether GitHub says the pull request merged | A disposable cache |
| Live output | Are we showing what a running process is producing now? | The reply an agent is writing | Memory |

**Keep a decision apart from the reading behind it.** Git owns which branch is checked out. That's an observation. The [branch saved at archive time](../../crates/protocol/src/model/workspace.rs) is a record. Roundhouse needs it to restore the workspace after the worktree is gone.

One [subscription](protocol.md#subscriptions) can carry all four kinds. The hub keeps [telemetry](observability.md) separately so it can expire without changing application state.

## History

**If a decision helps explain how a chat behaved, record it as a chat event.** An unchanged title alone can't tell you whether a check kept it, failed or never ran.

Record the outcome and the evidence a later write would erase. Refer to earlier events by `seq`. [Derive diagnostics](observability.md#what-belongs-in-a-chat) from the same event. A [record](#records) can keep the latest result for quick access.

- **Only the hub [appends events](../../crates/hub/src/store/events/recording.rs).** Only a migration may rewrite them. Preserve each event's position in the chat (`seq`) and among the agent's or subagent's events (`place`) so references still work. Archiving keeps the history. [Deleting the workspace](../guide/guides/archive-a-project.md#delete-permanently) erases it.
- **Acknowledge only durable progress.** [Commit the worker's cursor](../../crates/hub/src/store/scheduling/reporting.rs) with any events and record changes in one transaction. If the hub crashes [before acknowledging a report](../../crates/hub/src/scheduling/tests/recovering.rs), the cursor identifies the source and the last position the hub applied.
- **Resolve each prompt, approval and run only once.** [Replaying a report](../../crates/hub/src/store/scheduling/tests/recording.rs) can't repeat its effects. If the worker disappears before confirming delivery, [preserve the uncertainty](../decisions/prompt-delivery.md).

## Records

**Commit each record with its revision.** If an event changes the record, commit all three together so anyone who sees the event can read the updated record. Give [removals a revision](../../crates/client-core/src/records/by_revision/held.rs) too, so a late update can't bring a deleted record back.

**Advance a record's revision only when its client-visible fields change.** The [test for repeated writes](../../crates/hub/src/store/same_again/rule.rs) requires a case or an explicit exception for each database table with a revision. It checks only the writes listed there.

## Observations

- **Say [whether a reading is current, dated or unknown](../../crates/protocol/src/model/observation/observed.rs).** Current means something actively keeps it up to date. A recent reading alone stays dated. After a [restart](../../crates/hub/src/hub/observations/tests/restarting.rs), restored readings start dated.
- **Define what each observation belongs to and when it expires.** [Archiving](../../crates/hub/src/hub/observations/tests/still_there.rs) clears worktree readings but keeps the workspace's pull request status. A run's tool list expires with the run.
- **Never let a [late report](../../crates/hub/src/hub/observations/tests/changing.rs) overwrite a newer reading.** Before accepting it, check that the subject still exists and the [worker or run](../../crates/hub/src/hub/observations/tests/keeping.rs) still speaks for it.
- **Make cache loss safe.** Read again or leave the value unknown until its owner reports it. Looking at a workspace never starts its worker. Show the last reading if available.

When [adding an observation](../reference/layout.md#observations), implement the hub's [`Kind` trait](../../crates/hub/src/hub/observations/kind.rs).

## Live output

**Only the current source can update live output.** The hub's [`Transcript`](../../crates/hub/src/session/transcript.rs) ignores writing from a replaced run. After a disconnect, a client can show the [last complete terminal screen](../../crates/client-core/src/client/open_terminal/window/rows.rs) until it has a fresh picture.
