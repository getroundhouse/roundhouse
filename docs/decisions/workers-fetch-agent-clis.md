# Workers download managed agent CLIs directly from their publishers

**Status:** Decided and built.
**First recorded:** 2026-12-16.

When a worker needs a managed CLI, it looks in a cache on its machine for the [version its adapter pins](agent-cli-version.md). If the package is missing, the worker downloads it directly from the publisher. It checks the download against the digest its build carries for that package and platform.

The [agents-managed crate](../../crates/agents-managed/) keeps the [complete package](../reference/agent-contract-tests.md#choosing-a-cli-package) together. Codex, for example, needs a helper beside its executable to run commands. Versions sit side by side so a download leaves running agents alone.

Local workers share a cache per user outside the worktrees. Choosing the executable leaves the user's CLI settings, login and conversations in their usual locations.

The worker building a [base image](base-image-is-an-instance.md) can fill the same cache inside the image. Each copy can reuse matching packages. A new worker can fetch a different version without rebuilding the project or replacing the workspace. This replaces the [microsandbox provider's setup script](microsandbox-provider.md) as the way to install managed CLIs.

A worker checks the installed files the first time it needs each package. A lock keeps concurrent workers from installing the same release twice. After a worker has secured its copy it can remove other copies installed at least a day ago, provided no worker still holds them. An image build tries each publisher once and keeps any warning in the build output. The next worker that needs the missing CLI retries the download.

## Chosen over

- **Sending packages through the hub.** The hub could download each package once for all its workers. It would have to store packages for other platforms and serve large downloads alongside chat traffic.
- **Hosting a Roundhouse mirror.** Older packages could stay available after a publisher removes them. Roundhouse would have to store and serve every supported package.
- **Bundling the packages with Roundhouse.** First use could work offline. Every installation would carry every agent for its platform, including agents the person never uses.

## What it costs

Every machine missing a package needs access to its publisher. Several workspaces copied from an older image can each download the same update. If the publisher removes a release, a worker without a cached copy can no longer fetch that version.

An [older hub can run a newer provider](providers-are-published-apart.md). A worker that still searches `PATH` needs the CLIs installed separately in a fresh sandbox. The microsandbox provider leaves CLI installation to the worker.
