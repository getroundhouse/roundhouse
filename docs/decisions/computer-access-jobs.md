# Commands on connected computers use rRPC jobs

**Status** Built.
**Decided** 2026-12-26.

The hub assigns a job ID before it [calls the desktop](hub-calls-the-desktop.md). If the connection drops after a command starts, the hub can ask what happened without running it twice.

The desktop records the outcome before returning it. It can return the result in the first reply or return the job ID so the hub can watch for completion. If either reply is lost, the hub can look up the original job while the desktop [keeps its result](computer-access-command-results.md).

Discovery and resolving a folder remain queries. Workspace shell commands keep their existing path.

## Chosen over

**Always start a job and then watch it.** A quick command would cost another round trip even when the desktop already has its result.

## What it costs

The desktop must limit how long it keeps results and how much space they take. A [running command](computer-access-disconnect.md) can finish after a disconnect even if the hub never collects its result.
