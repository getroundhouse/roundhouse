# Observability

Each process configures `telemetry-sdk` once in `main`, before components create instruments. Give logs, metrics and spans the same `service.name`. The app opens private files and flushes pending exports before suspension. *Not built:* the CLI.

Components emit each event once through `tracing`. Use OpenTelemetry's APIs directly for spans and metrics. Keep local logs working through export failures. Sampling out a trace must leave logs and metrics available.

## Logs

- Write one JSON line per event with time, level, target, stable event name, fixed message, fields and context. Put values in fields so wording can change without breaking searches. Skip non-JSON lines when reading.
- A hub or worker run from a terminal writes text there instead. The desktop app also writes text to stderr.
- Use `tracing` spans only for shared log context. *Not built:* client requests include the request ID but lack workspace and session IDs.

| Level | Meaning |
|---|---|
| `error` | Data loss or a problem that requires intervention |
| `warn` | Unexpected failure the product recovered from or worked around |
| `info` | A milestone that explains later events |
| `debug` | A frequent step or expected failure |

Default to `info` for Roundhouse and `warn` for dependencies. `ROUNDHOUSE_LOG` overrides both, except in the [gateway](../../apps/gateway/src/run.rs) and [certificate function](../../apps/certificate-function/src/run.rs).

## What belongs in a chat

**If someone revisited this chat six months from now, would knowing this happened help explain its behavior?**

If so, keep the fact as a diagnostic event in the [session log](events.md). The same fact can also appear in `hub.log`. Log level has no bearing on what the chat keeps.

For example, keep the request to restart an agent and the outcome. Acquiring the lock to start it belongs in the process log alone.

Use the [diagnostic catalog](../../crates/diagnostics/src/catalog.rs) to name each fact, its source and its fields. If the chat already records an event, project the fields from it. Keep the same chat and sequence number when showing, copying or logging that fact. Emit the debug log once the hub commits the event. Replaying the same numbered worker event adds nothing.

Build a diagnostic snapshot from hub state and recorded events. Reading it never contacts a worker. Report missing evidence explicitly. A connected worker alone cannot confirm that an agent is running. Zero calls requires coverage across the run.

## What a log may hold

**Never log secrets.** Omit them from `Debug` too. Paths, account names and email addresses are allowed.

Keep user and agent content out at every level, including files, dictation and hint words. The sole content exception is a panic. Log its message, location and backtrace. A panic message can quote input. Keep it in the private log.

**The hub trusts Roundhouse clients to protect content and choose destinations.** Before queueing or exporting telemetry, clients check signals, fields and values against their declarations. Exclude secrets, raw panic text, raw errors, command output and user or agent content.

The hub takes device identity from the authenticated connection. Service and instrumentation scope names are descriptive only.

## Where logs go

Keep user-only files in the data directory on the machine being logged. The hub and app write `hub.log` and `app.log`. The hub captures each worker's stderr under `worker-logs/`. The process that opens a file passes it to the writer.

Before launch, rotate a log over 10 MiB, keeping one previous file. A hub running as a service handles rotation itself on startup. A running process writes to the same file throughout.

Filter the private log and hub export independently at the `tracing` subscriber. Choose local events by name so an `info` event like a successful reconnect survives. Local log settings must leave hub collection unchanged. The phone uses independent filters.

Keep startup, connection changes, delivery failures, recovery, loss summaries and serious faults in the local log. Write exporter failures locally even when the queue cannot open. Never feed those failures back into the exporter. Send routine dictation progress only to the hub.

Export from the hub and workers to external OTLP destinations only when opted in through standard `OTEL_*` variables. *Not built.*

## Metrics and traces

JSON logs within an active span carry its trace and span IDs. Keep recording IDs out of metric attributes.

Capture OpenTelemetry's `Context` before spawning a thread and attach it on that thread. Wrap a future with `FutureExt::with_current_context` before spawning it so the context is active only while the task is polled. Never hold an attachment guard across an await. See the [routing test](../../crates/client-telemetry/tests/client.rs).

The phone sends approved OTLP logs, measurements and spans over [Client 7](../../crates/protocol/src/client/telemetry.rs). The [hub store](../../crates/hub-telemetry/src/) records the authenticated device and the app instance in DuckDB. The phone excludes its private log and [delivery queue](../../crates/client-telemetry/src/) from iCloud backups.

Send observations about a hub, workspace or chat only to the owning hub. Choose destinations in `client-telemetry` before aggregation. Pass opaque IDs to the SDK and strip them before encoding OTLP. Keep the recording’s original hub through switches and retries. Send device-wide measurements to each hub paired at observation time. Missing attribution alone never makes a measurement device-wide.

The phone stores pending destinations by hub key. Discard pending deliveries when the user forgets a hub and check for forgotten hubs on launch. If the phone pairs with the same hub before cleanup succeeds, that hub can receive older batches. Leave the queue closed if the phone can’t read its saved pairings.

Carry trace context across processes. *Not built.*

**Attribute resource use to the process that incurred it.** Measure a process where it runs. Keep its readings separate from its children’s. Derive CPU use from the change in cumulative CPU time between observations of the same process lifetime. A reused PID or a continuing chat cannot establish that identity.

**Collect independently of readers.** The hub owns current readings and history. Keep only collection state and bounded unsent batches on a producer. Keep routine measurements out of the transcript.

**Preserve evidence even when its context is missing.** Record the authenticated source and both observation and receipt times. Match the source, workspace and run before attributing a reading to a chat. A late batch can fill a gap without displacing a newer reading.

## How much telemetry to keep

**Keep enough detail to investigate a stall after it passes.** Send measurements to the hub even when Performance Stats is closed. Preserve individual request timings and the worst frame with its timing breakdown in each interval. *Not built.*

| Signal | History on the hub | Volume per hub | Unsent per producer |
|---|---|---:|---:|
| Metrics | Device readings at 100 ms for the first hour, then one second through hour 24. Keep one-minute summaries for 30 days. | 2 GiB including summaries | 5 MiB |
| Logs | Debug for 24 hours, info and above for 7 days | 4 GiB | 10 MiB |
| Traces | Routine traces for 24 hours. Keep the whole trace for 7 days if the producer marks any span for extended retention. | 2 GiB | 5 MiB |

Producers mark errors, including timeouts. Each feature declares which span events, such as retries, and which durations warrant longer retention. The hub applies the same retention rules to every marked trace.

Decide retention for each signal independently. A warning in a log can outlive its trace. Count retained fields before compression. Each signal has a separate allowance so a burst of logs leaves the other signals intact. Volume can shorten history. The writer checks for cleanup as batches arrive. Session events stay with the chat.

Persist unsent batches across restarts for up to 24 hours. Remove a batch once all intended hubs acknowledge it. Evict the oldest batches first when a signal reaches its allowance. Preserve observation times, destinations and batch identities on replay. Apply the same rate limits to replay. The phone persists pending batches. Workers still keep up to five minutes in memory.

The hub records gaps it sees in each producer’s batch sequence. The phone keeps discard reasons in its private log. Each launch starts a new sequence, so a discarded final batch can leave no gap visible to the hub.

## What an agent can query

**Any agent can read all telemetry its hub retains across projects.** Transcript reads follow the [usual rules for agent tools](agents.md#the-workers-tools).

`get_telemetry_schema` describes signals known to this hub build before any data arrives. The hub stores structurally valid signals and fields from newer clients even when the catalog lacks their declarations. Agents can read them with `query_telemetry`.

Give every query the same time and result limits. Tell agents to start near the incident, select the fields they need and aggregate longer periods before requesting individual records. Report a limit explicitly so a partial answer cannot look complete.

Keep project labels so an agent can tell which work caused a slowdown. *Not built.*

## What isn't a log

A kept dictation recording is a separate file the user opted into. Link it to the log by ID.
