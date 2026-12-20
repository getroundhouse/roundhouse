# The hub indexes transcript text as it records each message

**Status** Chosen by the owner and built.
**First recorded** 2026-12-13.

A SQLite trigger updates a compact FTS5 trigram index in `hub.db` when the hub records a searchable prompt or final reply. The event and the index entry commit together. A backup preserves the same history in both. The index supplies candidate chat positions and the hub checks the original messages for literal matches.

## Why keep them together

A separate background index let the hub save messages independently of the search index. After a restore, a different message can take a position that the index has already covered. The index can silently miss it even when the hub ID, schema and chat length still agree. Rebuilding at startup repeats work. Verifying the indexed history adds state and a second read of the log.

The index added about 0.16% to the size of the hub measured. Only about 1.5% of events had searchable text. Most message writes stayed under a millisecond in a synthetic workload based on those proportions.

## What it costs

The migration builds the index once. Later backups include it. Some message writes take tens of milliseconds while SQLite maintains the index. An indexing error can prevent an event from being recorded.
