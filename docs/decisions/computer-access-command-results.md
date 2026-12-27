# The receiving app keeps completed command results in memory for up to 15 minutes

**Status** Built.
**Decided** 2026-12-26.

If a [command finishes while disconnected](computer-access-disconnect.md), the hub can recover its result by [job ID](computer-access-jobs.md). The receiving app keeps the exit status and a limited amount of output in memory for up to 15 minutes after the command finishes. It can discard a result sooner to stay within its memory limit.

## Chosen over

**Save results to disk.** The hub could recover results across an app restart. Brief interruptions need only an in-memory copy, and command output can contain secrets. A second copy on disk would need protection and cleanup.

## What it costs

If the app quits or drops the result before the hub collects it, the chat reports the outcome as unknown. The hub never repeats the command to recover its output. Output already delivered to the chat stays there.
