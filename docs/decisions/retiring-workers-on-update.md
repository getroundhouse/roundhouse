# Only an explicitly approved worker upgrade can interrupt running work

**Status** Decided on 2026-12-29. Qualifies [the hub's support for the previous version](hub-speaks-previous-version.md).

Automatic updates normally keep agents and terminals running. The owner can approve stopping workers for one named transition when keeping the previous protocol would require maintaining a second execution model. Worker 7 to 8 has that approval. Worker 7 reported sessions and Worker 8 reports executions with numbered turns.

Use a new protocol identifier for the break. The hub authenticates the previous worker by its ticket or registered key and recognizes its exact protocol. It asks the provider to end that worker and waits for confirmation before starting a replacement. A dropped connection or failed call alone cannot establish the worker's version.

Saved history and queued prompts remain available. An agent may already have changed files when its last report is lost. [Only the person resends a prompt the agent may have acted on](prompt-delivery.md).

## How older installations cross the break

The update feed names the worker versions a release can take over. For this transition, an installed updater with Worker 7 can select a release that runs Worker 8 and retires Worker 7. Keep and test each required step on every platform, including after pruning and promotion.

## Alternatives

- Supporting both versions keeps work running. For this change the hub would have to reconcile two different accounts of when prompts and turns finish.
- Reusing the identifier lets an incompatible worker connect repeatedly while its workspace loses the connection whenever the hub asks for reports.
- Publishing only the new version in the feed would leave older updaters unable to select the release that retires their workers.
