# Observability

Each process configures `telemetry` once in `main`, before components create instruments. Give logs, metrics and spans the same `service.name`. The app chooses destinations, opens private files and flushes pending exports before suspension. *Not built:* the CLI.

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

Default to `info` for Roundhouse and `warn` for dependencies. `ROUNDHOUSE_LOG` overrides both.

## What a log may hold

**Never log secrets.** Omit them from `Debug` too. Paths, account names and email addresses are allowed.

Keep user and agent content out at every level, including files, dictation and hint words. The sole content exception is a panic. Log its message, location and backtrace. A panic message can quote input and travels with the log on opt-in OTLP export.

Every agent on a hub can read its telemetry. Send only approved events and fields to that store. Exclude raw panic text, raw errors, command output and message content before sending. *Not built.*

## Where logs go

Keep user-only files in the data directory on the machine being logged. The hub and app write `hub.log` and `app.log`. The hub captures each worker's stderr under `worker-logs/`. The process that opens a file passes it to the writer.

Before launch, rotate a log over 10 MiB, keeping one previous file. A hub running as a service handles rotation itself on startup. A running process writes to the same file throughout.

Keep logs local by default. Standard `OTEL_*` variables opt the hub and workers into OTLP export. *Not built.*

## Metrics and traces

JSON logs within an active span carry its trace and span IDs. Keep recording IDs out of metric attributes.

Capture OpenTelemetry's `Context` before spawning a thread and attach it on that thread. Wrap a future with `FutureExt::with_current_context` before spawning it so the context is active only while the task is polled. Never hold an attachment guard across an await. See `crates/telemetry/tests/started.rs`.

The iPhone app writes dictation traces and metrics as local OTLP JSON in `traces.jsonl` and `metrics.jsonl`. Each rotates after 10 MiB, keeping one previous file. The app excludes these files and its log from iCloud backups.

Bridge structured events to OpenTelemetry Logs, carry trace context across processes and collect telemetry at the hub. *Not built.*

## What isn't a log

A kept dictation recording is a separate file the user opted into. Link it to the log by ID.
