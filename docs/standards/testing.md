# Testing

What a test runs in, which is its clocks and its environment, and how a test is written. Where each kind of test goes, and the hub it runs on, is in `docs/standards/test-levels.md`, the commands are in `docs/reference/commands.md`, and what a person has to judge by hand is in `docs/standards/manual-checks.md`. Known gaps are GitHub issues.

## What a test needs

**A test gets what it needs from the product's own design first, then from the tests, and only then from code for tests in the product.**

- **The product's own design** is a part made easier to configure, watch or stop, or one that can work another way, such as a hub that keeps its database in memory. The other way is a whole way of working, and the code that uses the part runs the same either way. The product needn't use it.
- **The tests** do the rest from outside, with a stand-in program, their implementation of a trait, their own environment or cleaning up after themselves.
- **Code for tests in the product** is anything else: a hook a test reads or sets through, a shortcut past the work, or a branch on which way it was given. It's for where the others don't work or are much more complicated, and a comment says why. Code that only lets a test read something is cheap. Code that makes a build for tests run differently needs the strongest reason. The part that decides takes a plain value, and only what starts it knows the value is a test's.

## Waiting

- **A test waits with the `waiting` crate** until what it waits for holds, failing at a time limit, or, to see that something doesn't happen, for a bound in which it could. `clippy.toml` refuses a sleep anywhere else, so one the product, a stand-in or a paused clock needs `#[expect]`s the lint and says why.
- **A window test waits for what it reads next.** A chat's record and its events reach the window apart, so a chat can be `SessionStatus::Idle` before the transcript draws the turn's end. Wait with `Ui::wait_idle_with`, `Ui::wait_for_the_turn` or `Ui::wait_for_turn_after`, since `tools/policy` refuses a bare wait for `Idle` in `apps/desktop/tests/ui/`. `Ui::settle` plays only the frames the app asked for.
- **A process a test starts never stays up for a set time,** which a busy machine can outlast. It waits for a file the test makes, as the fake agent's `-until` commands and a `Gate` do. A script polls no more often than every 0.05 seconds, and one that runs until it's stopped sleeps 30 or more. `tools/policy` refuses a shell `sleep` between the two.

## Timers

- **A test doesn't wait out one of the product's timers.** One in the product's own process moves a test clock: tokio's, paused, or GPUI's, with `advance_clock`. One that starts a process has it take shorter timers, as below. Only a dependency's timer that a test can neither move nor shorten is waited out.
- **A test runs a real hub and its workers as `daemon_for_tests`,** the daemon with its own `main` in `tools/stand-ins/`. It takes from the environment what only a test gives, such as `hub::Timers`, `hub::Watchers` and `worker::Timers`, and passes it to the same code the product's `main` runs. A timer a test would otherwise sit through goes in one of those.
- **Tests shorten the timers that only make them wait, and keep the product's time limits,** which `FOR_TESTS` does for every e2e and UI test's hub. A limit guards against a slow process, which one on a busy runner is. Only a test about a limit, or one waiting it out to find a killed process gone, changes it, through `TestDaemon::start_with`. It shortens it, or, to see that something didn't wait for it, lengthens it far past its own wait, as `patient_with_workers` does.
- **A test's hub runs none of its background watchers unless the test is about one of them,** which `Watchers::NONE` sets for every e2e and UI test's hub. So unrelated startup checks and periodic pollers don't race tests that never asked for them.
- **The window's timers run on GPUI's clock, which a test moves.** A wait by the system's clock, such as how long quitting waits for the hub, takes a global a test sets.

## Environment

- **A process a test starts runs in a `process::testing::WholeEnvironment`, not the test's environment,** so nothing of whoever runs the tests reaches it, such as a token or a coding agent's variables. It keeps `PATH` and where temporary files go, and the test sets the rest. `TestDaemon` and `hub_environment` make one, and a hub a client starts gets its `Daemon`'s, by `in_environment`.
- **No hub a test starts outlives it, even when the run is killed.** The tests' daemon stops with its workers once the test's process has gone, as `process::testing::TestProcess` says, and a `TestDaemon` stops every hub its app started. A real hub's data directory comes from `process::testing::tmp_dir`. CI fails a run that leaves a hub running, with `.github/hubs-left-running.sh`.
- **The tests' daemon takes where it calls GitHub from the environment,** as `hub::GithubConfig::from_env` says, so a test points it at `hub::GithubStandIn`.
- **A test makes and reads its repositories with `process::testing::git`,** which reads none of the person's git config.
- **The worker's unit tests give what the product's code starts `testing::given`,** the same environment, never `Environment::NONE`, which `tools/policy` refuses there.

## Writing tests

- **Name each test in plain words for the behaviour it holds,** since tests are the executable record of detailed product behaviour. Check `git blame` on a test before changing its assertion.
- **Test each guarantee at the narrowest boundary that proves it.** Assert what can be observed: returned values, stored state, effects, and state left unchanged after a refusal. Separate setup, the action and assertions with blank lines.
- **Each level in `docs/standards/test-levels.md` tests its own guarantees.** A behavior tested at one level appears at a higher one only as one example showing the wiring.
- **A change extends the test that covers what it changes.** One more case of a rule a test already covers is a row in its table or an assertion beside the others: a field added to a record, a kind added to an enum. A new test is for a guarantee no test covers. A test that would start as another does, and differ in one input or assertion, is a case of that one, so they share the cost of their setup.
- **What several callers share is tested once, where it's defined.** A generic type's rules are tested on an instance made up for the test, and a helper's against the helper. Each caller gets one example of the wiring, and tests only what it adds. So a rule that holds for every agent, column or kind of record is one test that goes through them all.
- **A few unit tests sit beside their code.** When they grow, they move to `foo/tests.rs`, declared with `#[cfg(test)] mod tests;` in `foo/mod.rs`.
- **A crate keeps one integration test binary,** `tests/<name>/main.rs` with its modules beside it, since each file directly in `tests/` links separately.
- **Integration test files start with `#![cfg(test)]`.** Clippy only lets code unwrap under `#[test]` or `#[cfg(test)]`, so without it a helper in `tests/` gets flagged. A fixture shared beyond one file goes in a module declared `#[cfg(test)]`.
- **A program a test runs in place of another, or of the product's `main`, is a `[[bin]]` of a separate package in `tools/stand-ins/`,** which depends on only what the program uses. Editing the crate whose tests run it then doesn't rebuild it. Each `[[bin]]` sets `required-features = ["testing"]` with optional dependencies behind `testing`, so a build of the workspace that isn't for tests skips stand-ins. It's test code, so it can unwrap with one `#![expect(…, reason = "…")]` at the top.
- **Tests depend on stand-ins through Cargo artifact dependencies (`bindeps`), never by running `cargo build` during a test.** Root `Cargo.toml` declares each stand-in in `[workspace.dependencies]` with `artifact = "bin"`, callers add `{ workspace = true, features = ["testing"] }` in `[dev-dependencies]`, and tests read its path from `env!("CARGO_BIN_FILE_<DEP>_<BIN>")`. Cargo builds every needed stand-in in parallel before any test starts, under both `cargo test` and nextest. `tools/policy` enforces this structure and refuses spawning `cargo` in tests.
- **A test passes under `cargo test` and under nextest,** which CI runs. nextest gives each test a separate process, where `cargo test` runs a binary's tests in one, so a `OnceLock` in a test runs once per test under nextest. Work that should happen once per run, such as `tools/policy` reading `cargo metadata`, takes a file lock in `CARGO_TARGET_TMPDIR` via `process::testing::once_per_run`, keyed by `NEXTEST_RUN_ID`. nextest skips doc tests, and CI runs none while the workspace has no doc tests.
- **Code for tests in the product is behind `#[cfg(test)]`,** so the product never builds it. When tests in another crate or in `tests/` use it too, it's behind the crate's `testing` feature, gated `#[cfg(any(test, feature = "testing"))]`, so its unit tests have it without the feature. A way of working that only tests use isn't gated.
- **A crate names itself in `[dev-dependencies]` only for a feature `cfg(test)` can't give its tests:** `testing`, for its tests in `tests/`, or a part of the product a feature leaves out, such as `models`' `download`. Naming itself can link a second copy into its unit tests.
- **A test makes a session, workspace, event, subagent or child worktree from `protocol::fixtures`,** behind protocol's `testing` feature, and sets only what it's about, with struct update syntax. A field added to a record then changes one builder rather than every test that makes one. A test of how a record reads on the wire, such as one from an older peer, spells out its JSON instead.
- **A protocol break is tested against the version before it.** Its PR spells out the previous version's wire form of each message it changes, in `crates/protocol/tests/compatibility/`, and tests that the hub still reads and answers it. *Not built:* CI running a turn with older releases' workers.
- **Laws, invariants and round trips are property tests** with fixed seeds that shrink a failure to its smallest case. An example beside a law pins only what the law doesn't.
- **Errors are asserted by variant or code, not by message.** The exception is text the user sees, which is what a UI test is about.
- **A test takes under 5 s in CI's `test` and `macos` jobs, and CI fails one that takes over 10 s,** even if it passed, since every PR and the merge queue wait for the tests. A test that's big on purpose is made as small as still catches what it's for, or checks the same thing a cheaper way. The one exception is the tests of a chat's helper in `apps/daemon/tests/e2e/computer.rs`, since opening an app through Cua's driver takes seconds. The `macos` job runs them apart from the limit, only for a PR that changes Cua's copy, the helper or those tests, as the owner decided on 2026-12-11.

Tests that can't fail prove nothing. When a behavior matters, break it on purpose once and confirm a test notices.
