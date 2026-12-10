# Client, gallery and UI tests run the real hub in memory

**Status:** Built. `client_core::fake_hub` is removed; migrating remaining `Stack` UI tests to `test-hub` continues under `#3567`.
**First recorded:** 2026-12-10.

Client, gallery and headless UI tests run the real `hub::Hub` in process inside the dev-only `test-hub` crate rather than against a separate fake hub.

`test-hub` runs `hub::Hub` over an in-memory SQLite database (`vfs=memdb`), a fixed clock, in-memory storage and host seams, a full-duplex in-memory `WorkerLink` backed by a stand-in worker, and a cross-platform in-memory `BytePipe`. Request recording, holds, hang-ups and canned overrides live in a wire interceptor in `test-hub`, outside `hub`.

Previously, `client_core::fake_hub` reimplemented the client protocol in about 3,000 lines of hand-maintained Rust. Every new record, observation, RPC or subscription rule had to be implemented twice and kept in parity with SQLite triggers through test-only shims in `protocol`. Because `fake_hub` lived inside `client-core` behind a `testing` feature, `client-core` also carried an optional `terminal-state` (Ghostty) dependency.

Running the real hub in memory eliminates protocol drift, removes the `protocol` parity shims and `client-core`'s optional Ghostty dependency, and preserves deterministic gallery snapshots and sub-second test runs without spawning processes or sockets.

## Chosen over

- **Keeping `client_core::fake_hub` beside `hub`.** Lower short-term cost, but every protocol feature or fix had to be implemented twice and tests could still pass against fake behavior that diverged from SQLite and `hub`.
- **Running a real `roundhoused` subprocess with SQLite on disk (`Stack`) for every UI test.** Exercises the real hub, but process startup, disk I/O, iroh transport and real clock or ID nondeterminism make gallery snapshots impossible and UI suites much slower.
- **Putting test helpers inside `hub` without a separate crate.** `hub` must not depend on `client-core` or `terminal-state` (`docs/principles/layers.md`). A separate dev-only `test-hub` crate joins them cleanly while policy checks keep it out of every production build.

## What it costs

- **A small `testing` feature on `hub`.** `hub` exposes `Hub::in_memory`, seeding methods and an in-memory `WorkerLink` opener behind `#[cfg(any(test, feature = "testing"))]`.
- **Seeding must stay faithful to `hub`'s invariants.** Synthetic `World` fixtures pass through real SQLite triggers, monotonic revisions and hub validation rather than arbitrary in-memory structs.
