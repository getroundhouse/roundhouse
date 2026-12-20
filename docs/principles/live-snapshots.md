# Live snapshots

## What a live snapshot is

**A live snapshot loses its value as soon as it falls behind.** A five-minute-old change count is still useful as a dated [observation](observations.md). A five-minute-old terminal screen isn't.

The hub keeps the latest snapshot in memory for new subscribers and never persists it.

- **Reply.** The tail can hold several messages while subagents stream alongside the main agent. The finished message's event replaces its live text.
- **Terminal.** A picture supplies the missing rows, possibly over several frames. Display it only when `whole`. A fresh watch discards the previous watch's rows and any partial picture. The snapshot ends with the shell.

## Sending one

A client starts with a whole snapshot, then applies changes in order on one connection. A reconnect or excessive lag calls for a fresh snapshot. This bounds the backlog without a revision counter.

**Only the current run can change the live reply.** Each launch has a higher run ID. The hub tags the agent's events and deltas with it and drops stale deltas. Late events still enter the log but can't change the session's status or clear the new run's tail.
