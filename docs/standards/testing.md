# Testing

**A check can be worth running once without being worth maintaining.** Explore freely while making a change. Keep tests that help someone change the code safely later.

## What deserves a test?

**If every dependency kept its [guarantees](../../AGENTS.md#golden-rules), what could still go wrong here?** Look at who owns the decision and how the parts fit together. If two places make the same decision, see whether one can own it for both.

- If both layouts read the same selected tab and resizing only changes the layout, there's little reason to test that resizing preserves the selection.
- A person can keep typing while a save is in flight. Even if the save succeeds, the editor could lose the newer text when it handles the reply. Test [how the editor handles it](../../crates/client-core/src/unsaved_edit/tests/saving.rs).

**What would the user lose?** Weigh the likelihood and consequence of a regression against the cost of writing, running and maintaining the test. Give weight to everyday workflows, past regressions and mistakes that are hard to notice or undo. Even a rare loss of work can warrant a test. For a minor, obvious regression that's cheap to fix, a local check may be enough.

**Test shared behavior once, where it's defined.** Use the [narrowest level](test-levels.md) that proves it. Trust what the types enforce. A caller that just passes a value through may need no test. Go wider when the interaction matters, such as a shortcut acting on the wrong workspace after focus moves.

**When revisiting tests, start from the behavior.** Check `git blame` before changing an assertion. Understand the original risk and what prevents it today. Combine overlapping cases or retire redundant coverage. Ask the [owner](who-decides.md) before dropping a requirement. Follow the [flaky test rules](merging.md#a-flaky-test) when a test fails intermittently.

## Writing tests

- **Name the behavior in plain words.** Separate setup, action and assertions with blank lines. When only an input or assertion differs, extend the existing test with a table row or an assertion.
- **Assert observable results and effects.** For an edit the hub can decline, [call the generated client](../../crates/hub/src/hub/machine_info.rs), check the refusal and verify the data stayed intact. Match errors by variant or code. Check wording when the text people see is the behavior under test.
- **Keep expectations independent of the implementation.** Choose inputs that distinguish the outcomes. If you're unsure an assertion proves anything, try the original failure or temporarily break the behavior. That tells you what the test detects. It doesn't tell you whether the risk warrants a test.
- **Use property tests for laws, invariants and round trips.** Generate inputs or event orders with a fixed seed and shrink failures. Add examples only for what the property leaves open.
- **Test a protocol break against the previous version.** Spell out the old wire form of each changed message in [compatibility tests](../../crates/protocol/tests/compatibility/). Check that the hub still reads and answers it. *Not built:* CI running a turn with older releases' workers.

## Waiting

**Wait for evidence of what you need next.** Sending a command, the hub accepting it and the window drawing the result are separate events. Sleeping, counting frames or reaching a deadline proves none of them.

- **Keep wait conditions read-only. Dispatch the action once.** Check readiness and act on the same target in one window update. When testing blocked input, try it while the block is in effect. Waiting for the control to become enabled would miss the case.
- **Distinguish new results from old ones.** A chat can be `Idle` before the transcript draws its last event. After sending another prompt, use `Ui::wait_for_turn_after` with the previous sequence so the previous turn can't satisfy the wait. Desktop tests can also use `Ui::wait_idle_with` or `Ui::wait_for_the_turn` when the turn is unambiguous. Policy rejects a bare wait for `Idle`. `Ui::settle` plays only the frames the app requested.
- **Control the step that can race.** [Hold the handoff](../../crates/worker-execution/src/execution/tests/unconfirmed.rs), request Stop, then deliver the late answer. To check that nothing happened, let the work that could cause it finish. To show shutdown is still waiting, [hold the handler and poll the drain](../../crates/rrpc-runtime/src/shutdown_tests.rs).
- **Use shared deadlines to fail stuck waits.** Use `waiting::thread::wait` or `waiting::task::wait` for conditions, `waiting::task::for_signal` for futures or `rx.recv_timeout(waiting::LIMIT).expect("the reply")` for a channel.
- **Have a child process wait for a signal** such as a file the test creates. A shell script can sleep up to 0.05 s between checks or at least 30 s when the test will stop it. Never rely on it staying alive for a fixed time.

[Policy](../../tools/policy/tests/policy/waits.rs) rejects new fixed waits, stopwatch assertions and local deadlines. Reduce or remove the entry in [wall_time.txt](../../tools/policy/tests/policy/wall_time.txt) when removing a wait. Reserve exceptions for [performance measurements](../reference/performance.md) and unavoidable dependency timers. List just the call and explain why beside it. Clippy rejects raw sleeps. Where the product, a stand-in or a controlled clock needs one, `#[expect]` the lint and say why.

## Timers

- **Move a clock the test controls.** Use `tokio::time::advance` on paused time, GPUI's `advance_clock` for windows or an injected clock. [Check a deadline](../../crates/browser/src/pages/settling.rs) just before and when it's due. For a window's system-clock waits, such as quitting, use a global the test sets. Wait out a dependency's timer only if you can neither move nor shorten it.
- **Shorten delays and keep production time limits.** A busy runner can be slow. The [test executables](../../tools/stand-ins/daemon-for-tests/) `daemon_for_tests` and `worker_for_tests` read `hub::Timers`, `hub::Watchers` and `worker::Timers` from the environment. Use `FOR_TESTS` timers and `Watchers::NONE` for UI and end-to-end tests. Enable only watchers under test.
- **Change a limit with `TestDaemon::start_with`** only to test the limit or wait for a killed process to disappear. Shorten it or, to prove work finishes independently of it, lengthen it well beyond the test's wait.

## What a test needs

1. **Start with the product design.** Make the part easy to configure, observe or stop. A hub with an in-memory database runs the same code for callers as one backed by disk.
2. **Supply the rest from the test.** Use a stand-in, a trait implementation or an isolated environment. Clean up afterwards.
3. **Add a test hook to the product only when the alternatives fail or add substantial complexity.** Explain why in a comment. Prefer read-only access. Changing behavior in a test build needs the strongest reason. Pass plain values to the code that makes decisions. Only the caller should know where they came from.

## Environment

- **Isolate child processes** with `process::testing::WholeEnvironment`. It keeps paths for programs and temporary files. Supply the rest so tokens and agent variables stay out. `TestDaemon` and `hub_environment` do this. Pass the environment to a client's `Daemon` with `in_environment`. Worker unit tests use `testing::given`. Policy rejects `Environment::NONE` there.
- **Stop every hub and worker even if the test dies.** Use `process::testing::tmp_dir` for real hub data. `TestProcess` lets the daemon detect the test's exit. `TestDaemon` stops hubs the app started. [CI checks for survivors](../../.github/hubs-left-running.sh).
- **Use `process::testing::git`** to isolate repositories from personal Git config. Point the daemon at `hub::GithubStandIn` through `hub::GithubConfig::from_env`.

## Test modules and features

- Keep a few unit tests beside their code. Move larger suites to `foo/tests.rs` with `#[cfg(test)] mod tests;` in `foo/mod.rs`. Test helpers directly and generic types on synthetic instances.
- Keep one integration test binary per crate at `tests/<name>/main.rs` with modules beside it. Each file directly in `tests/` links separately. Start integration test files with `#![cfg(test)]` so Clippy permits helpers to unwrap. Put shared fixtures in a `#[cfg(test)]` module.
- Gate test-only product code with `#[cfg(test)]`. For integration tests or other crates, use `#[cfg(any(test, feature = "testing"))]`. Leave genuine configuration options available in production even if only tests use them.
- A crate can link twice if it lists itself in `[dev-dependencies]`. Do so only for features `cfg(test)` can't supply, such as `testing` for integration tests or `models`' `download`.
- Build sessions, workspaces, events, subagents and child worktrees from `protocol::fixtures` with the `testing` feature. Override just the relevant fields with struct update syntax. Spell out JSON for wire tests.

## Stand-ins

- Give a program replacing another executable or the product's `main` a separate package in [tools/stand-ins](../../tools/stand-ins/). Depend only on what it uses. Set `required-features = ["testing"]` on each `[[bin]]` and gate optional dependencies behind `testing` so ordinary builds skip it. One `#![expect(…, reason = "…")]` can allow unwrapping throughout.
- Use Cargo artifact dependencies (`bindeps`) so Cargo builds stand-ins before tests start. Set `artifact = "bin"` in the root `[workspace.dependencies]` and `{ workspace = true, features = ["testing"] }` in callers' `[dev-dependencies]`. Read `env!("CARGO_BIN_FILE_<DEP>_<BIN>")`. Policy rejects spawning Cargo from tests.

## Running tests

Tests must pass under both `cargo test` and nextest. The former shares a process within a binary. CI uses nextest, which isolates each test and skips doc tests. For work shared across processes, use `process::testing::once_per_run` with `CARGO_TARGET_TMPDIR`. It locks a file and checks `NEXTEST_RUN_ID`.

Keep each test under 5 s in CI. [Regular Linux and macOS runs](../../tools/ci-tests/src/run.rs) fail if any test [exceeds 10 s](../../tools/ci-tests/src/report.rs), even when it passes. Reduce the input or use a cheaper level. Opening apps through Cua takes seconds, so [macOS CI](../../.github/workflows/ci-macos.yml) runs [those tests](../../apps/daemon/tests/e2e/computer.rs) separately on relevant changes, outside the limit.

See [commands](../reference/commands.md) and [manual checks](manual-checks.md).
