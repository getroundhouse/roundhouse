# CI tests, builds and caches

## Which tests run on each platform

**Change which tests run in [`ci-tests`](../ci-tests/src/selection.rs).** The Rust selection gives `list`, regular CI and [stress runs](../../docs/reference/commands.md#stress-tests) the same set of nextest tests. A `--filter` can narrow that set.

**Change how tests run in the [nextest profiles](../../.config/nextest.toml).** Profiles set concurrency, timeouts, retries and JUnit output. Leave `default-filter` unset. Use a filter in an override to apply a setting to specific tests, such as limiting how many Chrome tests run together.

For example, `cargo nextest run --profile windows` applies Windows settings alone. To see which tests Windows CI selects, [build the runner](../../docs/reference/commands.md#run-cis-tests-locally) and run `target/debug/ci-tests.exe list windows` on Windows.

**Run the built `ci-tests` binary directly.** `cargo run` passes its package variables to the Cargo process that Nextest starts. The `ring` build script tracks `CARGO_MANIFEST_DIR` and `CARGO_PKG_*`, so switching between Clippy and tests rebuilds `ring` and its dependents.

- [Linux](../../.github/workflows/ci-linux.yml) runs the whole workspace.
- [macOS](../../.github/workflows/ci-macos.yml) lints the workspace. The [Mac selection](../ci-tests/src/macos/selection.rs) picks packages to build and tests to run. It covers tests near platform-specific code, desktop UI tests and agent contracts. It excludes galleries. Regular CI can also run `macos-apps` when changes affect opening apps.
- [Windows](../../.github/workflows/ci-windows.yml) builds selected packages because some test targets need Unix. It runs only the contracts in `agents-managed` and selected end-to-end tests in `daemon`. Regular CI also runs doctests for packages tested in full and a [CLI smoke test](windows-smoke.sh).

To reproduce the smoke test in Git Bash, run `cargo build --locked -p daemon -p worker-app -p cli --bins`, then `tools/ci/windows-smoke.sh .context/windows-smoke`. Pass a new directory each time.

## Which jobs run

[Plan](../../.github/workflows/ci.yml) selects checks for the proposed merge. The queue requires `checks` and can reuse a passing PR result for the exact Git tree. Otherwise it selects checks from the merge group's diff. [Windows](../../.github/workflows/windows.yml) runs separately so it stays advisory even when Stable checks the entire CI run on `main`.

On pushes to `main`, all three platforms refresh their caches by building the same test packages as a PR without running the tests. Mac and Windows also prepare Chrome and the agent harnesses. Windows builds the CLI, hub and worker for the smoke test. Manual runs still execute tests, even on `main`.

When GitHub requests CI for a merge group on `main`, [queue cleanup](../../.github/workflows/cancel-stale-ci.yml) cancels older merge-group CI runs whose commits have left the queue. GitHub can give a replacement group a different branch, so CI's per-branch concurrency setting alone cannot catch it.

Rust and build input changes also require [`cargo rh check`](../publish/README.md#build-and-check). Edge rehearses [app](../../.github/workflows/release.yml) and [provider](../../.github/workflows/release-providers.yml) packaging independently. See [running one Edge target](../publish/README.md#run-one-edge-target).

Run `node --test tools/ci/*.test.mjs` to check workflow logic and setup scripts. Run `cargo test --locked -p ci-tests` to check selection, command arguments and [reports](../ci-tests/src/report.rs).

## Linux builds

Add shared packages to [linux-packages.sh](linux-packages.sh). If a tool affects compiled output, include its version in [linux-toolchain.sh](linux-toolchain.sh). Cargo can reuse a binary after its linker changes. Keep the toolchain hash in every cache restore prefix for `target/`.

On PRs and merge groups, Linux builds and runs tests in separate steps to keep disk reads out of test times.

### Timing the Linux policy tests

License and dependency checks read manifests for other targets. Cargo holds the package cache lock while unpacking missing crates. CI runs `cargo fetch --locked` before building. A large build can evict those manifests from memory, so the second Cargo invocation reads them back before nextest starts timing.

To reproduce a restore, copy the cached index, archives and Git databases into a fresh `CARGO_HOME`. Compare fetching all targets with `cargo fetch --locked --target aarch64-unknown-linux-gnu`. Start each run from a fresh copy.

## Self-hosted runner priority

The `priority` label gives a job a head start of 0 to 60 minutes without interrupting running jobs. CI on `main` normally gets 30 because its sticky disks seed other builds. Merge groups get 20, including changes from Renovate once queued.

Ordinary PRs, manual builds and [Mac refreshes for shared source](#what-a-mac-cache-refresh-buys) get 10. Automatic Edge and TestFlight builds and manual stress tests get 5. Renovate PRs get 0, even when a person reruns them.

## Self-hosted runner caches

Run the [checkout action](https://github.com/zlangbert/homelab-ci-action#checkout) before [Rust setup](../../.github/actions/homelab-rust/action.yml) so it can read the checkout's toolchain pin. The sticky disk keeps the checkout and `target/`. Temporary files stay on the VM so Windows can unpack tools without crossing a symlink.

**Cold build or full disk.** Look for `Sticky workspace` or `Continuing cold` in the checkout log. A missing PR number after merge or a change in disk size can prevent reuse. Check which volume held the checkout before resizing it.

**Missing test binaries.** [Pruning](https://github.com/zlangbert/homelab-ci-action#unused-cargo-build-units) runs after successful and failed jobs. If Windows stops at lint, the next build may need to recompile tests. Cancelled jobs skip pruning.

### Compiler cache

Expand **sccache** in the job summary. Compare cache size with the limit and hit rates by language and tier. On Windows, check C/C++ hits to see whether tests reused DuckDB objects from Clippy. A Rust cache hit restores a library but leaves incremental state local. The first edit can still require a full rebuild.

The [shared cache](https://github.com/zlangbert/homelab-ci-action#sccache) needs `id-token: write` from the caller. PRs can read it. Pushes, scheduled builds and manual runs on `main` can also write. Merge groups and jobs without an identity use only the local cache.

## Comparing build memory and time

Run `gh workflow run build-profile.yml --ref BRANCH` for a clean Linux ARM64 workspace and test build. Only scheduled [Build profile](../../.github/workflows/build-profile.yml) runs update history and [report sustained increases](../build-profile/src/history.rs). The `build-profile` artifact includes Cargo timings, tool versions and per-compilation data in `profile.json`. Check toolchain hashes before comparing commits.

- **For a single target**, Cargo reports the largest resident set of one process, including linking. A dash in the compiler or linker column means a sample was missing or ambiguous.
- **For sandbox sizing**, use peak anonymous memory across Cargo and its children. It includes overlapping work and excludes the file cache. Splitting a crate can reduce individual peaks while leaving this peak high.

### What Cargo rebuilt

Compare `Checking` and `Compiling` lines. Separate Cargo's `Finished` time from nextest's `Summary` time. To find the first changed input, repeat the command on a warm checkout with `CARGO_LOG=cargo::compiler::fingerprint=info`. For dependencies, inspect `cargo test --workspace --locked --no-run -Z unstable-options --unit-graph` on the pinned nightly.

### Comparing VM sizes

Use independent copies of the same starting disk and the same source edits. Include a shared crate change. An unchanged checkout measures how quickly Cargo skips work. Vary CPUs, memory and Cargo jobs separately. Keep nextest concurrency fixed and compare test counts, slow tests and failures.

- **Windows.** Find the GitHub job ID in SigNoz's **CI Runners - Guest Telemetry** dashboard. Compare busy cores, available memory, page file use and disk latency.
- **macOS.** Time a pair of jobs through completion, including startup and queueing. Check memory pressure and swap on the host and guests. Sample `df -k /tmp` during builds because temporary files share guest RAM with compilers.

### What a Mac cache refresh buys

Compare completed jobs per hour and median and 95th percentile queue waits under sustained load. Include [Edge](../../.github/workflows/release-app-macos-arm64.yml) and [TestFlight](../../.github/workflows/testflight.yml) jobs. They share runners with CI but keep separate disks. A refresh pays for itself when later jobs save more runner time than it occupied, including startup and teardown.

Changes to build inputs, toolchains and Mac CI setup warm the cache immediately. Other pushes to `main` skip the Mac for 30 minutes after the last Mac job on `main` finished, even if it failed. Skipped jobs don't restart the cooldown.

After the cooldown, any push can refresh changes to Rust source in `protocol`, `fetching` or `process` since the last successful Mac CI job on `main`. Check **Plan** for the refresh notice. There's no timer. If Plan can't find that job in one page of recent CI pushes within 15 seconds, it skips the extra build. If the cumulative diff hits GitHub's 300-file limit, Plan requests the refresh in case a shared change is missing.

### Timing a TestFlight build

Build two consecutive upload commits in order. Keep the helper's `target/` separate from the app's `CARGO_TARGET_DIR` and reuse both. An unchanged scheduled check between builds should leave the app's build units intact.

Measure the wait for testers from workflow creation to `App Store Connect processed it` in the upload log. `Uploaded` marks the start of processing. Use existing logs since `iphone upload` publishes a build.

## Refreshing Renovate manifests

See [Renovate configuration](../../.github/renovate.json5) for schedules and PR limits. For agent CLIs and rustup, the [refresh workflow](../../.github/workflows/renovate-refresh.yml) accepts [a single version change](renovate-proposal.mjs) from Renovate. It runs generators and tests from the base checkout. [Roundhouse Bot](../../infra/README.md#roundhouse-bot) commits the manifest only if the branch still points to that proposal.

- **Agent CLIs.** GitHub can report the previous PR head just after a push. The bot waits for the push's `synchronize` event to request auto-merge. If that fails, rerun **Request auto-merge** only while the same commit heads the PR.
- **Rustup.** A version change alone fails setup even on a warm disk. If an installer is missing, retry once Rust publishes it. To verify downloads and regenerate locally, run `node tools/ci/refresh-rustup.mjs VERSION`. Merge manually.
