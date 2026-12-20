# Observability

## Logs

Each process's `main` configures `tracing` through `logging`. *Not built:* the iPhone app and CLI.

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

Keep user and agent content out at every level, including files, dictation and hint words. The sole content exception is a panic. Log its message, location and backtrace. A panic message can quote input and travels with the log if export is enabled.

## Where logs go

Keep user-only files in the data directory on the machine being logged. The hub and app write `hub.log` and `app.log`. The hub captures each worker's stderr under `worker-logs/`. The process that opens a file passes it to the writer.

Before launch, rotate a log over 10 MiB, keeping one previous file. A hub running as a service handles rotation itself on startup. A running process writes to the same file throughout.

Keep logs local by default. Standard `OTEL_*` variables opt the hub and workers into OTLP export. *Not built.*

## Metrics and traces

Use OpenTelemetry's tracing API for spans across processes. Logs within a trace carry its ID automatically. *Not built.*

## What isn't a log

A kept dictation recording is a separate file the user opted into. Link it to the log by ID.
