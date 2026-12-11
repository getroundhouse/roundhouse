# Client, gallery and UI tests run the real hub in memory

**Status:** Built in part. The worker under these tests is still a stand-in, `test-worker`, which the real worker is to replace.
**First recorded:** 2026-12-11, in #3654.

A test of a client, a gallery screen or a headless window connects to the real `hub::Hub`, which runs in the test's process and keeps everything in memory. The dev-only `test-hub` crate starts it.

Before this, `client_core::fake_hub` answered the client protocol from about 2,800 lines written for tests. Each new record, observation, request or subscription rule was written twice, and a test could pass against behaviour the hub doesn't have.

## How it's built

- **A hub that keeps everything in memory is the product's code,** built without the `testing` feature. Whoever starts one gives it each thing a running hub finds on its machine, and keeps a clone to script or read. That's the clock, where workers arrive, and what stands for `gh`, `ssh`, pairing and the model preflight.
- **A test's client speaks the real protocol to it.** A proxy in `test-hub` sits between them, where a test reads what was asked, holds a request or a reply, or hangs up.
- **A test's starting records are seeded, and what happens after is asked for.** `Hub::seed_*` writes through the store and tells clients as the hub does for the same change. `TestHub::ask` sends a real request.
- **Workers reach it through the hub's `Provider` trait and the real framing,** and behind those `test-worker` answers, with agents scripted as typed Rust turns.

## Chosen over

- **Keeping `client_core::fake_hub`.** Every protocol change is made twice, and the two drift.
- **A real daemon for every window test.** A process, a database on disk and iroh for each test is slow. A real daemon's IDs and times also differ from run to run, so a gallery picture can't come out the same. The window tests that need a real restart, crash, setup script, PTY or pairing still start one.
- **A hub that branches where a test started it.** The first build of this had the hub take an empty path to mean it ran in memory, skip its reads of GitHub when told to, and pair a device by itself. Each was a second behaviour that only tests ran. Giving the hub a value for each leaves one behaviour.
- **The harness inside `hub`.** `hub` can't depend on `client-core` or `terminal-state`, as `docs/principles/layers.md` says.

## What it costs

- **Seeding is code for tests in the hub,** behind `testing`. Each kind of record a test starts with needs a function that writes it as the store does and tells clients as the hub does.
- **The hub in memory runs nothing that `run` starts beside a hub,** such as the watchers that read GitHub and check logins each minute. A test that needs what one would record seeds it.
- **`gh`, `ssh`, pairing and the model preflight are traits with one implementation in the product and one in tests,** which `docs/standards/rust.md` allows at the product's edge.
- **The stand-in worker is a second implementation of the worker's side of the protocol.** Only one check holds it to the real one: a scripted session's events are checked against the laws of a session's log as its hub is dropped.
- **Replacing it with the real worker costs time,** since each workspace then needs a real git repository, and the worker starts a git process for every read. Reading git in the worker's process would win most of that back.
