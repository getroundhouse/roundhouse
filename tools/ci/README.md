# CI builds and caches

Run `node --test tools/ci/*.test.mjs` to test job selection in [ci.yml](../../.github/workflows/ci.yml), Rust setup, Renovate proposals and publication, the Linux build cache and how [agent-review.yml](../../.github/workflows/agent-review.yml) keeps its issue. The tests use synthetic GitHub responses and stand-in build tools. The `Plan` job needs no checkout or write permission.

## PR checks and releases

[CI](../../.github/workflows/ci.yml) selects jobs for a PR, merge group or push to `main`. It passes the event commit to [Linux](../../.github/workflows/ci-linux.yml) and [macOS](../../.github/workflows/ci-macos.yml). On a PR this is the proposed merge. Each platform owns its runners, caches and commands. Both use the same [nextest version](../../.github/actions/nextest/action.yml).

The merge queue requires `checks`. A PR that passes the required code checks leaves a record keyed by the Git tree. The queue can reuse it when the contents match exactly. [Windows](../../.github/workflows/windows.yml) calls [its tests](../../.github/workflows/ci-windows.yml) separately. That keeps Windows advisory even when Stable checks the entire CI run on `main`.

The [Actions sidebar](../../docs/reference/github.md#job-names-in-github-actions) can hide the middle of a job name. CI keeps the target with the stage, as in `Workspace / linux-arm64 · Test`. Edge puts the target in the group, as in `App · win-amd64 / Native / Build`. That keeps the target visible even when GitHub skips the whole workflow.

On PRs and merge groups, `Workspace / linux-arm64 · Test` runs the workspace tests. On pushes to `main`, `Workspace / linux-arm64 · Build tests` compiles them to refresh the cache. If the queue cannot reuse a passing result for the same tree, it runs the checks selected by the merge group’s diff.

For Rust and build input changes, `checks` also requires `Workspace / linux-arm64 · Check release builds`. It runs [`cargo rh check`](../publish/README.md#build-and-check) alongside lint and tests. The Linux jobs use their internal IDs (`lint`, `shipping` and `test`) in the Cargo and Zig cache keys.

[Release · Apps · Edge](../../.github/workflows/release.yml) and [Release · Providers · Edge](../../.github/workflows/release-providers.yml) rehearse packaging independently. A PR that changes only an app target workflow or a `release-app-*` action rehearses the apps. Changes to shared release tools rehearse both. Each run builds a publisher for its [target workflows](../publish/README.md#run-one-edge-target) to share. Each target can also run on its own. Only jobs on `main` use the release environment.

## Comparing build memory and time

[Build profile](../../.github/workflows/build-profile.yml) runs on `main` at 3:17 a.m. Pacific and on PRs that change the profiler or its workflow. To compare another branch, use **Run workflow** in GitHub Actions or run `gh workflow run build-profile.yml --ref BRANCH`. PR and manual runs leave the nightly history and issues alone.

Each run compiles the workspace and its tests from an empty `target/` with four Cargo jobs on Linux ARM64. The summary compares the largest workspace targets with the previous successful night and the readings seven and thirty days earlier. Check the toolchain hashes before attributing a change to a commit.

**Read the two peaks separately.** [Cargo](https://doc.rust-lang.org/nightly/cargo/reference/timings.html) reports the highest resident memory of one process per compilation, including linking. The compiler and linker columns sample each process's high-water mark. A dash means a sample was missing or ambiguous.

For sandbox sizing, compare the peak [anonymous memory](https://docs.kernel.org/admin-guide/cgroup-v2.html#memory) of Cargo and its children. It counts overlapping work and excludes the sampler and file cache. A crate split can lower individual peaks while leaving this one high. A large linker peak can include reclaimable file pages.

**Investigate increases.** The first 14 successful nights collect observations. After that, a new crossing of 2 GiB or a newly added target above it can open a tracking issue. A target already above 2 GiB must grow by both 10% and 256 MiB. Dependencies appear separately and never trigger an issue.

The comparison uses the median of up to seven previous nights, taking the lower middle reading for an even count. It holds that reference fixed until the increase clears. Two successive scheduled readings must confirm an increase. The workflow updates the same open issue when another increase qualifies. PR checks stay independent.

Download the `build-profile` artifact within 90 days for Cargo's HTML timings, tool versions and `profile.json` with every compilation, its features, duration and memory in bytes. Scheduled runs also carry a month of comparisons in `history.json`. Run `cargo test --locked -p build-profile` to test the [collector and reporting rules](../build-profile/).

## Linux build tools

[linux-packages.sh](linux-packages.sh) lists the packages shared by CI, its runner image, the build profiler and the development sandbox. Jobs that need a subset pass `LINUX_PACKAGES` to [the installer](../../.github/install-linux-packages.sh).

Cargo can reuse a binary after its linker changes. Each Linux job that caches `target/` runs [linux-toolchain.sh](linux-toolchain.sh) after installing its tools and before restoring the cache. The script logs the versions it hashes. Every restore prefix keeps that hash, so jobs can reuse builds across commits while a tool upgrade forces a fresh build.

When adding a tool that affects compiled output, include its version in the script. Jobs that build Ghostty pass `--zig`. Only x86-64 builds include NASM. Tools that run tests, such as nextest, can change without forcing a rebuild.

### Timing the Linux policy tests

The Linux test job caches crate archives. Each runner unpacks them into `~/.cargo/registry/src`. The Linux build alone leaves out crates that the license and dependency checks need for other targets. Cargo holds its package cache lock while unpacking them.

A big build pushes the unpacked manifests out of memory, even if plenty is free once it ends. The job builds the tests in one step and runs them in the next. The second step's Cargo check reads the manifests back before nextest starts timing.

To reproduce a cache restore, use a fresh `CARGO_HOME` with the cached registry index, archives and Git databases. Run `cargo fetch --locked --target aarch64-unknown-linux-gnu` to prepare only the Linux crates. Compare that with `cargo fetch --locked` before nextest, as CI does. Use a fresh copy for each run since the first check unpacks the missing crates.

## Home Lab checkouts and Rust setup

CI and release builds for macOS ARM64 and Windows AMD64 use [Home Lab checkout](https://github.com/zlangbert/homelab-ci-action#checkout), as does TestFlight. It maps only the checkout onto the sticky disk before fetching the commit. The runner's temporary files stay on the VM so Windows can unpack tools without crossing a symlink.

Checkout defaults to `clean: false` to keep `target/` and `persist-credentials: false` to remove Git credentials after the fetch. Run the tool cache presets afterwards so they can read the checkout's toolchain pin.

**If a build starts cold**, look for `Sticky workspace` or `Continuing cold` in the checkout log. A PR run can lose its PR number in GitHub's workflow run metadata after merge. Without that number Home Lab skips the disk and the build uses the VM's root disk. Changing the sticky disk size also prevents reuse until a branch or `main` saves a disk of the requested size.

[Home Lab Rust](../../.github/actions/homelab-rust/action.yml) uses the `rustup` preset on every Home Lab build. CI and release builds for macOS ARM64 and Windows AMD64 also cache Zig. The macOS release build adds the .NET SDK. TestFlight keeps the iOS app's Cargo output separate from the helper's.

After a successful or failed job, the [sticky cache action](https://github.com/zlangbert/homelab-ci-action#unused-cargo-build-units) prunes unused Cargo build units in each target directory the job used. If Windows CI stops at lint, the next job may have to rebuild test binaries. Cancelled jobs skip this pruning.

On Mac and Linux, [Rust setup](setup-rust.sh) installs rustup if missing and checks the checkout's [toolchain and components](../../rust-toolchain.toml) on every run. Without a disk, it installs in the runner's home.

Self-hosted macOS and Linux jobs share [installer checksums](rustup.json) with the [Linux release builds](../../.github/actions/release-linux-setup/action.yml). They apply when installing rustup. Rustup itself verifies the compiler, components and targets.

The self-hosted Windows AMD64 image supplies a verified rustup installer, Zig and NASM. [Windows Rust setup](setup-rust.ps1) runs the installer only when rustup is missing and checks the checkout's toolchain every time. The [AMD64 release build](../../.github/workflows/release-build-app-windows.yml) uses a separate `release` disk so Cargo pruning leaves CI's test builds intact. The Windows ARM64 build runs on a GitHub-hosted runner. Both targets run the built programs before sending the binaries to Linux for packaging and publication.

Linux and Windows share the [native app build](../../.github/actions/release-app-build/action.yml) and [smoke test](../../.github/actions/release-app-smoke/action.yml). Separate steps give just the smoke test a five-minute limit. After uploading the binaries, Linux and Windows ARM64 [clean and save the Cargo cache](../../.github/actions/release-app-save-cache/action.yml) on `main` if the exact key was missing.

### Compiler cache

When Cargo needs to compile, [sccache](https://github.com/zlangbert/homelab-ci-action#sccache) checks the local disk first. The action caps `cache/sccache` at 4 GiB per sticky disk by default. Without the disk, it uses temporary storage for that job.

Home Lab sets `SCCACHE_ALLOW_INCREMENTAL=cache` so sccache can reuse the outputs of incrementally compiled Rust libraries. A hit restores the compiled library but leaves rustc's incremental state local. After a cold checkout, the first edit to that library can still trigger a full recompile.

Give the build job `id-token: write` for the shared cache. A reusable workflow can inherit this permission from its caller. The Windows build does so because only its AMD64 caller needs the cache token. A PR can read the cache. Pushes, scheduled builds and manual runs on `main` can also write. Merge groups and jobs without an identity use the local cache alone.

The Linux guide starts with a fresh checkout and `target/`. It skips pushes to `main`, so it never seeds the shared cache. Reruns on a PR can reuse the compiler cache, toolchain and Cargo downloads on that PR's disk.

Expand **sccache** in the job summary for the full report. Check `Cache size` against `Max cache size` and compare hit rates by language and tier. A remote hit also fills the local cache. A local hit leaves the remote cache unchanged. GitHub-hosted release jobs use [GitHub's cache](../../.github/actions/release-cache/action.yml) separately.

## Refreshing Renovate manifests

The [Dependency Dashboard](https://docs.renovatebot.com/key-concepts/dashboard/) lists updates and their status. [Renovate](../../.github/renovate.json5) can open PRs on any run once releases meet their age requirements and there's room under the PR limits. No update needs dashboard approval. Only agent CLI updates use auto-merge.

Two schedules limit when Renovate opens PRs. On Mondays it proposes a new Rust nightly and includes any update to the Rust Docker image in the command examples. Every third day of the month (the 1st, 4th and so on), it can open separate PRs for compatible crates, `Cargo.lock` maintenance and microsandbox. Both schedules use UTC. Renovate can update an open PR any day.

Use Renovate's own digest updates when it can identify the release asset. For [agent packages](../../docs/reference/agent-contract-tests.md#choosing-a-cli-package) and rustup, a version determines a whole manifest. The [refresh workflow](../../.github/workflows/renovate-refresh.yml) accepts a single commit from Renovate changing only that version on the [matching branch](renovate-proposal.mjs). It runs the generator and tests from the base checkout. [Roundhouse Bot](../../infra/README.md#roundhouse-bot) commits the manifest only if the branch still points to the proposal.

GitHub can still report the previous PR head after accepting a push. For agent CLIs, the bot requests auto-merge when GitHub sends the `synchronize` event for its push. The request requires the event’s `after` SHA. A later rebase gets its own refresh. If the request failed and the same commit still heads the PR, rerun the `Request auto-merge` job.

Renovate can open a rustup PR any day. It waits for a manual merge. The [installer update](refresh-rustup.mjs) checks every download against Rust's published SHA-256. A version alone fails setup even on a warm disk. If a download is missing, rerun the refresh once Rust publishes it. To regenerate locally, run `node tools/ci/refresh-rustup.mjs VERSION` from the repository root.

If an action tag moves, the PR warns reviewers to verify the change with the publisher. PR checks can run the changed code before review.

## Measuring Windows CI

To run the [CLI smoke test](windows-smoke.sh) in Git Bash, build with `cargo build --locked -p daemon -p worker-app -p cli --bins`, then run `tools/ci/windows-smoke.sh .context/windows-smoke`. Pass a new directory each time. The script starts a hub in an isolated home, checks that it started on demand and stops it.

The sticky disk keeps the checkout, including Cargo's `target/`, Chrome and the agent packages. The `zig` preset keeps Zig's build cache. A new PR can start from the last main disk. A rerun on that PR can reuse its own disk.

The `cc` crate uses Cargo's wrapper, so the tests can reuse C++ objects from Clippy even when Cargo runs DuckDB's build script twice. Look for `Cache hits (C/C++)` in the [compiler cache report](#compiler-cache).

To measure incremental compilation, compare rebuild time and disk use after the same source edit on two warm trees, one built with `CARGO_INCREMENTAL=1` and one with `0`. An unchanged checkout lets Cargo skip both builds.

Compare the full job with an empty disk, an unchanged checkout and a change to a shared crate. Hold the image, toolchain, source change and starting cache contents fixed across VM sizes. Check the test counts and Cargo's `Compiling` lines.

Use the GitHub job ID in SigNoz's **CI Runners - Guest Telemetry** dashboard. Compare busy cores, minimum available memory, page file use and disk latency during Clippy, compilation and tests. Vary Cargo's build jobs separately from vCPUs. For a burst, time how long it takes to finish the same pair of jobs, including VM startup and any wait for capacity.

## Measuring macOS CI

For a disk space failure, check which volume held the checkout. The [Mac workspace job](../../.github/workflows/ci-macos.yml) requests extra root space for a build without a sticky disk. On a reused disk, compare free space with the previous job on the same PR.

In addition to Rust, every Mac job that builds [installs mold](pinned-mold.sh) to link with. CI and Release [install Zig](../../.github/mac-tools/zig.sh) for Ghostty, and CI alone installs nextest. When checking a warm run, look for downloads in each tool's step. The cache action removes old Zig versions after 14 days without use.

### Timing a TestFlight build

Build the commits from two consecutive [TestFlight](../../.github/workflows/testflight.yml) uploads in order on each runner. In a fresh checkout with the iOS target installed, set `CARGO_TARGET_DIR` to a directory outside the checkout for the app. Time `cargo build --locked -p iphone --target-dir target`, `target/debug/iphone compile OUT` and `target/debug/iphone what-to-test --since PREVIOUS`. Keep both directories when checking out the second commit. Building the same commit twice measures how quickly Cargo can skip the work.

To check pruning on the `testflight` disk, run an unchanged scheduled check between builds. The cache action should prune the helper's `target/` and keep all the app's build units in `cargo-target`. Check the action's post step for both counts.

Measure the wait for testers from workflow creation to the upload job's `App Store Connect processed it` line. The earlier `Uploaded` line marks the start of the processing wait. Use existing logs for both times. Running `iphone upload` publishes a build.

### What a refresh buys

Count PR and merge group jobs completed per hour while all macOS runners have work waiting. Check queue waits at the median and 95th percentile, since main has priority.

Count [Edge’s `App · macos-arm64 / Build`](../../.github/workflows/release-app-macos-arm64.yml) and TestFlight’s `App · iOS / Build` jobs alongside CI's `Workspace / macos-arm64 · Lint and test` jobs, including failures. They share the self-hosted macOS runners. Only one release build for `main` runs at a time. PRs that change packaging or build tools can use the remaining capacity.

Each job keeps a separate disk. A new PR can start with a copy of the corresponding main disk, so a release build on main warms the next PR's packaging build while CI on main warms its tests.

For the macOS app build, check the `setup-dotnet` log for `Skipping download`. Each build checks which SDK patch the channel offers. The release disk keeps a separate install per patch, so a new patch costs a download even on a warm disk.

- Each available slot gives 3,600 slot seconds per hour. Subtract the time spent refreshing main and divide by the **mean** occupancy of a PR or merge group to estimate capacity. Include startup and teardown. GitHub's job time alone misses both.
- A refresh pays for itself when the time it saves across jobs that use it exceeds its full occupancy. Count jobs from the time the new disk becomes available. A queued job can check out code older than the disk.
- Compare bursts with similar arrival rates, changes to shared crates and proportions of PRs, merge groups and repeat builds. Separate jobs that reuse a PR's disk from those that start from main. Check cancellations, failures and tests over the time limit too.

In `Plan`, look for the notice about shared crates. The first Rust push after a quiet spell can refresh main if it changes source in `protocol`, `fetching` or `process`. The 30-minute window serves as both a cooldown and a lookback. No timer retries a change that landed during the cooldown, so it can age out before the next push.

The window uses `updated_at` on completed main runs as an estimate of when the workflow finished. GitHub also returns a job record for a skipped Mac build. Its conclusion distinguishes a skip from a build that took a slot.

### What Cargo rebuilt

Read the previous and new revisions in the checkout log. In each Cargo step, compare the packages listed under `Checking` and `Compiling`. For nextest, separate Cargo's `Finished` time from nextest's `Summary` time. The filter chooses tests after Cargo builds the workspace.

On a Mac with a warm checkout, repeat the affected command with `CARGO_LOG=cargo::compiler::fingerprint=info`. Look for the first changed input. A change to a shared crate can leave every dependent with a stale fingerprint even with incremental compilation enabled. Touching an unchanged Rust source leaves its checksum intact. Build scripts can still watch modification times.

To see which targets depend on a crate, run `cargo test --workspace --locked --no-run -Z unstable-options --unit-graph` on the pinned nightly. Follow the dependency indices backwards from the crate. Check the mode, profile and features before treating two builds as duplicates.

### Comparing VM sizes

Use two VMs of the same size. Alternate the order of the configurations across pairs of runs. Use the same two changes and independent copies of the same starting disk in fresh VMs each time. Keep the image, checkout, toolchains, test selection and 12 nextest threads fixed.

1. Compare 12 and 14 CPUs at 16 GiB if both VMs can run at once at each size. Measure the time to finish **both** jobs and the total occupied slot seconds.
2. At the better CPU count, compare 16 and 20 GiB. Try 24 GiB if there is memory pressure. Sample `df -k /tmp` throughout the run to catch peaks on the RAM-backed volume. Track memory pressure and swap on the host and each guest. Temporary files and compilers compete for guest memory.
3. Repeat across both small and widely shared changes. Check the test counts, slow tests and failures. Verify any improvement under sustained load with the same cache policy.
