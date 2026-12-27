# A running command can finish after the desktop disconnects

**Status** Built.
**Decided** 2026-12-26.

If the [receiving desktop](hub-calls-the-desktop.md) loses its connection to the hub, it lets a command it already started run until it exits or reaches its time limit. The desktop supervises the command independently of the [call that started it](rrpc-call-ownership.md).

Pending requests for that computer expire. Existing permissions survive. No new commands start for that hub while disconnected. Reconnecting never repeats a command. Without a result, the chat reports the outcome as unknown.

## Chosen over

**Try to stop the command and its children on disconnect.** A brief network interruption could cut off a build or leave a change half applied. Stopping the command cannot undo changes it already made.

## What it costs

The command can keep changing files while the person cannot stop it from chat. The desktop [keeps the result briefly](computer-access-command-results.md) so the hub can collect it after reconnecting.
