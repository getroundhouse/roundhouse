# Observability

**Keep enough evidence to explain a problem after it's over.** Choose what to record by the question it answers and who can read it.

| Where | What it explains | Who can read it |
|---|---|---|
| Chat history | Why the chat behaved as it did, for the life of the chat | Whoever can read the chat |
| Local log | What happened inside one process, even when it couldn't reach the hub | Anyone with access to the file or terminal on that machine |
| Hub telemetry | How measurements, traces and selected log events fit together across machines, while the hub retains them | **Any agent on the hub, across projects** |

An agent restart can leave all three kinds of evidence. Keep the request and outcome in the chat. Log taking the lock locally. Use telemetry to investigate how long restarts take.

## What belongs in a chat

**If someone came back to this chat in six months, would knowing this happened help explain it?** Keep that fact in the chat regardless of log level or telemetry retention.

**Conversation content follows the chat's access rules.** People and agents who can read a chat may see its content in diagnostics when it helps explain what happened. A summary has the same access rules as the conversation it describes.

**Record each fact once.** If the chat already records the event, [derive the diagnostic](../../crates/diagnostics/src/recorded.rs) from the fields the [catalog](../../crates/diagnostics/src/catalog.rs) allows. Add a diagnostic event only for a new fact. Keep the same chat and sequence number in the UI, agent tools, copied details and [debug log](../../crates/hub/src/session/diagnostics.rs). Log once when the event commits. Replaying it adds nothing.

## What each destination can include

**Keep secrets out of all diagnostics.** [Token types](../../crates/protocol/src/model/tokens.rs) omit secrets from `Debug`. Check what ordinary strings and errors can reveal too.

**Keep conversation content out of operational logs and telemetry.** [Copy details](../guide/guides/chat-diagnostics.md#look-beside-the-message) and diagnostic exports omit it by default. This includes prompts, replies, summaries, files, commands and their output, dictation and hint words.

**Keep [log files](../guide/reference/where-data-is-kept.md#the-hubs-data) on the machine that writes them.** They may include paths, account names and email addresses. The same event can reach the hub with fewer fields. For example, the phone can report [that the app panicked](../../crates/telemetry-sdk/src/telemetry.json). The panic message can quote input and must stay local.

**Filter at the source.** Before queueing or sending telemetry, clients check signals, field names and [values](../../crates/telemetry-sdk/src/client/definitions/attribute.rs) against their `telemetry.json` declarations. Send an error category in place of raw error text. The hub identifies the device from the [authenticated connection](../../crates/hub/src/server/telemetry.rs) and accepts [newer fields](../../crates/hub-telemetry/src/query/tests.rs) its catalog doesn't know yet. Any export to an external telemetry service requires explicit opt-in.

**[Choose destinations when observing](../../crates/telemetry-sdk/src/client/routes.rs), before aggregation.** Dictation diagnostics go to the hub in use when recording started, even after a hub switch or retry. If the owning hub is unknown, send nothing. Only explicitly device-wide signals go to all hubs paired at observation time.

**Keep [dictation recordings](../guide/guides/dictate-a-prompt.md) only with explicit consent.** Recordings stay on the device. Never send them as telemetry.

## Collection and delivery

- **Collect before anyone asks.** To investigate a stall afterwards, we need readings from when it happened. Build [chat diagnostics](../../crates/hub/src/hub/tools/mcp/reads/diagnostics/current.rs) from existing evidence without starting or contacting a worker.
- **Keep the product working if delivery fails.** Queue without waiting for delivery. [Filter local logs and exports independently](../../crates/telemetry-sdk/src/logs.rs). Record delivery failures locally without feeding them back to the exporter.
- **Bound queues, retries and history.** Give each signal a [separate allowance](../../crates/hub-telemetry/src/retention.rs) so a flood of logs can't evict measurements or traces. Rate-limit replay too. Preserve batch identity across retries and acknowledge only after commit.

## Reading the evidence

- **Say what's missing.** A connected worker doesn't prove an agent is running. Report [zero credential requests](../../crates/diagnostics/src/tests.rs) only if the worker tracked them throughout the run.
- **Keep the source, observation time and receipt time.** Match the worker, workspace and run before attributing a reading to a chat. A late reading can fill a gap without displacing a newer one.
- **Measure a process where it runs.** Keep its children's costs separate. Compare CPU readings only within one process lifetime, since the OS can reuse a PID.
- **Keep [queries](../../crates/hub-telemetry/src/query/tests.rs) read-only and confined to telemetry.** Report time and result limits explicitly so a partial answer can't look complete.

## Logs

Emit each event once through `tracing`. Use a [stable name, fixed message and values in fields](../../tools/policy/tests/policy/logs.rs) so searches survive a change of wording.

| Level | Meaning |
|---|---|
| `error` | Data loss or a problem that needs a person |
| `warn` | An unexpected failure the product recovered from |
| `info` | A milestone that explains later events |
| `debug` | A frequent step or an expected failure |
