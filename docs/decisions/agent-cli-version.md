# Each adapter pins the CLI version its worker runs

**Status:** Decided and built.
**First recorded:** 2026-12-16.

When Roundhouse manages an agent's CLI, the adapter in the worker determines which version runs. Pinning the version lets us test the same combination of adapter and CLI that people use.

A [worker can outlive a hub update](../principles/versions.md). If two workspaces have workers from different builds, each keeps using the CLI its adapter pins. Changing the pin takes effect when the worker with the new adapter takes over.

[Managed delivery](workers-fetch-agent-clis.md) comes first. The worker checks that the downloaded package matches the pin. In Mac CI, the [agent contract tests](../reference/agent-contract-tests.md) run the pinned CLI through its adapter against a scripted model.

## Changing a pin

Run `cargo run --locked -p agents-managed-sync -- codex 0.177.4` from the repository root, with the agent (`claude`, `codex` or `antigravity`) and release you want. Omit the version if Renovate has already changed it. Review the URLs and hashes in the adapter’s `package.json` and run `cargo test --locked -p agents-managed -p agents-managed-sync`.

The [refresh tool](../../tools/agents-managed-sync/) reads Anthropic’s manifest or downloads the other publishers’ packages and checks them against [their release metadata](../reference/agent-contract-tests.md#choosing-a-cli-package). Google publishes only its current manifest for each platform. Wait for all platforms to reach the same version before updating Antigravity.

## Reviewing what changed

When a pin changes on `main`, [a workflow](../../.github/workflows/agent-review.yml) lists the agent in an open issue titled "Review what changed in the agent CLIs", with the versions since the last review and the publisher's release notes where there are any. Whoever reviews them files an issue for anything Roundhouse should use or adapt to, then closes the issue, even with nothing to file. The next change opens another, starting from the versions the last one ended at.

## Chosen over

- **Letting the CLI update itself.** A change in how it asks for approval or reports tool calls could reach a worker before its adapter has been tested with the change.
- **One version for every worker on a hub.** Updating the hub could pair a worker that stayed on the previous build with a CLI its adapter has never run.

## What it costs

A fix from the CLI's publisher reaches a managed installation only after the pin changes and the worker updates. Workers sharing a machine may need different versions at the same time.
