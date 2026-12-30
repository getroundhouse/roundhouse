# Merging

## Before pushing

**A push or rebase adds no local checks.** We accept an occasional CI failure to avoid repeating CI's work in every checkout.

- Run the policy tests as part of each change. They check code and docs without building the apps.
- Treat conflicts resolved by hand as edits. Rerun only checks whose inputs changed.
- Run more only for a specific risk, a failure or an explicit request. Skip `cargo check` for code the tests compiled.
- Shared drawing code needs all three galleries on a Mac. CI skips them because its VM draws text differently.

Task-specific checks still apply, including `docs/standards/toolchain.md` for a new Rust nightly and `third_party/README.md` for a new release of gpui-kit or Cua. `docs/reference/commands.md` lists the full checks.

## The merge queue

GitHub's merge queue squashes each PR once CI's `checks` job passes against `main` and the PRs ahead of it. Queue only when the owner asks.

`gh stack merge` queues the stack through the named PR. Each PR lands as a separate commit. PRs that land together publish one build, so a stack can ship in parts.

- **After a conflict**, GitHub removes the PR and those above it from the queue. Rebase and queue them again with `gh stack merge` once CI passes.
- **Before pushing to a queued branch**, remove the PR with GraphQL's `dequeuePullRequest`, which also turns off auto-merge. Queue it again once CI passes.

## A flaky test

Reproduce the failure enough to estimate its frequency. Find the cause in the code and repeat the test to confirm the fix. Put the fix in a separate PR off `main`.

Prefer [local stress runs](../reference/commands.md#run-cis-tests-locally) to keep shared runners available for PRs. Consider the [Stress tests workflow](../reference/commands.md#stress-tests) when you need another platform, the failure only happens in CI, or you want to look for flakes across a suite.

## A break in the worker protocol

A PR that breaks the worker protocol merges only once each platform has published a release that includes the previous break, since every platform's apps update in steps. The app's update crosses one break at a time, as `docs/principles/versions.md` says, so it needs a published release between every two breaks to step to. Until then, CI's `steps` job, which runs `tools/update-steps`, fails the PR, in the queue too. Queue it again once those releases are published.

A build can also say the oldest release it updates from, its floor, since its hub can't migrate the database of a release before that one, as "The database" in `docs/principles/state.md` says. The floor moves only at a break in the worker protocol, to a release the update feed keeps for apps to step to on every platform, and to none newer than the last release whose hub doesn't speak the break's oldest workers. An app from before releases said their floors then steps through it as it steps through the break. The `steps` job fails a floor that breaks either rule, and `tools/publish` refuses one that got past it, as it does a break. *Unconfirmed.*

A published break in the worker protocol is fixed forward, not reverted. An app can have one worker on the break's version and an older one still at work. That app would take the revert as an update, and its hub would stop the newer worker, with its agents. The exception is a break that got past the `steps` job. `tools/publish` refuses to publish it, and every release after it, on a platform that has no release to step to, and only a revert gets that platform publishing again.
