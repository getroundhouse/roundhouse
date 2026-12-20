# One worker executable for local workspaces and sandboxes

**Status:** Decided.
**First recorded:** 2026-12-20, in #4243.

Ship the hub and worker as separate executables. Local workspaces and sandboxes use the same worker, including the helpers it starts through its own executable. A sandbox needs neither the hub's database engine nor the CLI. Each Linux target publishes a worker archive and includes its name, size and checksums in the signed record for that version. This lets an older hub find its exact worker after the feed stops listing it.

Keep the existing sandbox filename and version line so independently released providers can install the worker. On a desktop or server, copy and check both programs before starting that build. A surviving worker keeps its build's hub executable marked in use so cleanup leaves its helpers available.

On a Mac, sign `Contents/Helpers/Roundhouse Worker` inside the existing hub bundle and keep the detached launch. The [permission checks](../reference/macos-permissions.md) found the desktop or service retained responsibility. [1Password](../reference/1password.md) showed the detached worker's filename immediately.

## Chosen over

- **One executable for both roles.** Every new sandbox downloads code it never runs, including DuckDB.
- **A separate worker build only for sandboxes.** This keeps the desktop smaller but leaves two configurations of the same program to test and ship.

## What it costs

Desktop and service installs carry some shared code twice. A Linux release also stores a second archive for each processor. An existing Linux service that only extracts the hub and CLI needs a fresh install.
