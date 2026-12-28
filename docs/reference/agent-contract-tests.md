# Agent contract tests

An agent contract test runs a scenario through the agent’s adapter and checks the behavior Roundhouse relies on. For example, after a person cancels a command, the agent must report the turn as cancelled and accept the next prompt.

[Linux and macOS CI](../../.github/workflows/ci.yml) test the pinned Claude Code, Codex and Antigravity packages through their Roundhouse adapters. [Windows CI](../../.github/workflows/windows.yml) runs the same contracts and remains advisory. Each CLI talks to a scripted model on the loopback interface. The tests need no login, make no paid requests and never update fixtures.

## Running the tests

Run all 15 contracts on Linux, macOS or Windows, or rerun one by its nextest name with either runner.

```sh
cargo nextest run --locked -p agents-managed --test contracts
cargo nextest run --locked -p agents-managed --test contracts scripted::codex::resume
cargo test --locked -p agents-managed --test contracts scripted::codex::resume
```

The tests use the [worker’s installer](../../crates/agents-managed/src/launch.rs) and its launch settings. A test fetches a missing package into `target/tmp/agent-clis`. CI runs [`agents_for_tests`](../../crates/agents-managed/examples/agents_for_tests.rs) first so downloads don’t count against individual tests’ time limits. The regular nextest run selects each contract separately.

The [shared scenarios](../../crates/agents/src/conformance/scenarios.rs) cover command output, cancellation, resume, thinking and plan approval. The [managed agent tests](../../crates/agents-managed/tests/contracts/scripted.rs) run each scenario once per agent.

On Windows the harness can use Git Bash or PowerShell. Both evaluate the arithmetic in `plain_turn` directly. For `cancel_command`, both can redirect a loopback ping to the file the test waits for before interrupting the command.

Each scripted harness gets a clean environment, a temporary home and a scratch project. The tests point model requests at the local server and check that it received a request. They use synthetic keys where needed.

**Running locally gives the harness and its commands your file and network permissions.** The tests apply no OS sandbox. The proxy settings discourage other HTTP requests only in clients that honor them.

## What a trial checks

A scenario is the same whatever it's played against: the steps a driver takes, driving the agent through `AgentProcess` as the worker does, and checks of what the adapter made of the trial, in Roundhouse's terms, such as a command call's `CallKind` rather than the CLI's name for its tool. Each agent's binding gives each scenario a script, which says what the scripted model replies. A trial plays a scenario once, against one of two models:

| Against | What the CLI talks to | Costs | Its capture |
|---|---|---|---|
| The scripted model | A stand-in for the model's API on 127.0.0.1, whose every reply the script makes | Nothing, and it goes the same way every time | Can be saved as a fixture for replay |
| The real model | The real API, on the binding’s selected small model | Billed by the provider | Never kept, since it says what the account is and has used |

A scenario played against both checks that the script does what a real model does, closely enough that the checks hold on both. One only a script can make happen, such as a model that thinks on cue, is played only against the scripted model.

Every trial whose steps all ran also checks that the agent accepted each prompt once, and that the log keeps the capability laws. The driver keeps a log as a hub would, numbered as a hub numbers it: each prompt and decision, recorded before it's sent, each launch and exit, and each of the agent's events under its run. `capability::laws` then checks that log against what each run claimed, as its `AgentProcess` says, so a trial fails when the adapter settles something twice, ends a turn with one of its requests open, or records something its run doesn't claim.

## Inspecting a failure or recording fixtures

On Linux and macOS, the `conformance` example runs the same scenarios by hand. It finds a locally installed CLI by default. To reproduce a CI failure, pass the absolute path to the executable in the test cache with `--cli`. Select `claude` (the default), `codex` or `antigravity` with `--agent`. Omit scenario names to run all five.

```sh
cargo run --locked -p agents --example conformance -- --agent codex --cli PATH --out .context/conformance resume
cargo run --locked -p agents --example conformance -- --agent codex --cli PATH --save
cargo test --locked -p agents --test conformance codex
```

- `--out DIR` keeps scripted captures and model requests for inspection, including failed trials.
- `--save` replaces the fixtures for passing scripted trials. Review the changes before accepting them.
- `--paid` also runs four scenarios against the vendor’s service using a real login. Only a script can make a model think on cue. Vendor calls can incur charges and their captures are never saved.

### Choosing a CLI package

The [package updater](../../tools/agents-managed-sync/src/publishers.rs) checks ARM64 and x86-64 on macOS, Windows and Linux. Roundhouse ships Linux builds for glibc. Google now publishes Antigravity only for glibc on Linux. Anthropic offers separate Claude Code packages for glibc and musl, and the Codex musl package runs on both.

The CLI's version alone can't identify what a trial ran. On an Apple silicon Mac, Codex 0.177.4 copied alone printed the expected version and completed a turn, but `plain_turn` failed because the CLI couldn't start `codex-code-mode-host`. Adding that executable beside `codex` let the command run.

- **Claude Code.** Anthropic's [signed manifest](https://code.claude.com/docs/en/setup#verify-the-manifest-signature) gives the size and SHA-256 of each platform's executable. For [2.1.347](https://downloads.claude.ai/claude-code-releases/2.1.347/manifest.json), the [compressed files](https://downloads.claude.ai/claude-code-releases/2.1.347/manifest.zst.json) have separate checksums. Check the executable after decompression. The [installer](https://claude.ai/install.sh) fetches the latest CLI to perform the install even when asked for a particular version. The scripted trial sets [`DISABLE_AUTOUPDATER=1`](https://code.claude.com/docs/en/setup#disable-auto-updates).
- **Codex.** In [0.177.4](https://github.com/openai/codex/releases/tag/rust-v0.177.4), `codex-package_SHA256SUMS` covers `codex-package-<target>.tar.gz`. Keep the [package directory](https://github.com/openai/codex/blob/rust-v0.177.4/scripts/codex_package/README.md) intact and pass the path to `bin/codex`. The [single executable can list models but fail to run a command](codex-cli.md#code-mode-and-commands). The `plain_turn` scenario checks the command's output.
- **Antigravity.** Google's [Unix](https://antigravity.google/cli/install.sh) and [Windows](https://antigravity.google/cli/install.ps1) installers read a manifest for the target. Its URL stays the same across updates. Save the URL **inside** the manifest, which names the build, and the accompanying SHA-512. For 1.5.32 the digest covers the archive on macOS and Linux, and the executable on Windows. The Unix installer extracts `antigravity` and names it `agy`. Google documents [`AGY_CLI_DISABLE_AUTO_UPDATE=true`](https://antigravity.google/docs/cli/troubleshooting/#resolve-self-updater-locks-and-failures) to disable background updates.

## Captures and replays

A trial captures each launch of the CLI, with what it was launched with, each line the adapter writes to the CLI and reads from it, in the order it did, and each exit. The adapter tells them to a tap the trial gives it, through its `spawn_tapped` entry point, which only a `testing` build has. A step that waits for something only the CLI's world shows, such as a file a command makes as it starts, adds where it saw it. A fixture is a scripted trial's capture, with what changes every trial though nothing else does made the same: the scratch directory is named `/scratch`, each UUID is numbered in the order it first appears, with each kind of request the adapter makes by itself given its own range, Claude’s reported times are zeroed and its plan files are named by order. Codex captures keep native durations and terminal IDs. A Claude fixture captured again therefore differs only where the CLI or the adapter did something else, which includes where and how often the adapter asks by itself, and what the CLI's context held when it answered.

A replay plays the same scenario through the adapter's own process code, with a stand-in for the CLI: a script that hands the adapter's arguments, stdin and stdout over to a replayer, which writes what the CLI wrote. Wherever the adapter wrote a line in the capture, the replayer waits until it writes the same line again, but for the IDs it makes afresh each time, such as a prompt's, which it maps to the ones in the capture. What the adapter asks by itself, as when a turn ends, it answers whenever it comes, as the CLI answered it in the capture. A step that waited on the world waits until the replayer has written all that came before where it saw it.

So a replay fails when a scenario's check doesn't hold of what the adapter made of the CLI's output, and when the adapter launches the CLI with other arguments, writes a line the capture doesn't have, doesn't write one it does, or writes one otherwise.

## Claude's binding

`claude::conformance` scripts the Messages API and captures stream-json. It selects Haiku by full ID at the lowest effort because the alias can switch to Sonnet in [plan mode](claude-cli.md). Scripted trials use a scratch Git repository, a private `CLAUDE_CONFIG_DIR`, a synthetic key and `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC`.

In the scripted `resume` trial, the model asks a question before the CLI stops and another after it resumes the same chat. The two approval IDs must be nonempty and distinct. Reusing an ID could let a late answer to the first question reach the second.

A vendor trial uses this machine’s login and settings. The example removes a parent Claude session’s variables before starting and cleans up the trial’s conversation and plans. Set `ROUNDHOUSE_CONFORMANCE_TOKEN` to a token from `claude setup-token` to use a separate home and config directory.

## Codex's binding

Codex and Antigravity share the `conformance::json_rpc` driver for live trials and replays. Each binding supplies the scripted model, launch settings, fixture normalization and cleanup.

Codex can return a session ID from `exec_command` while the command is still running. When that happens, the script waits for output with `write_stdin`. Otherwise the turn can finish before the adapter receives the command result.

`codex::conformance` scripts the HTTP Responses API and captures app-server JSON-RPC. The test writes the scripted provider’s URL and settings to `config.toml` in a temporary `CODEX_HOME`. The [adapter tests](../../crates/agents/src/codex/tests/plans.rs) also check that a plain reply in plan mode ends the turn without asking for approval. Vendor trials use the machine’s Codex sign-in, run `gpt-6-luna` at Low effort and delete the trial’s native thread afterward.

## Antigravity's binding

`antigravity::conformance` points `GOOGLE_GEMINI_BASE_URL` at a scripted Gemini `streamGenerateContent` endpoint and supplies a synthetic `GEMINI_API_KEY`. It captures ACP JSON-RPC 2.0 and normalizes local ports and tool timestamps. Vendor trials use the machine’s Antigravity sign-in, run `gemini-4-hydrogen` at Low effort and remove the trial’s conversation files under `~/.gemini/antigravity-cli/` when the home is known.

## After a CLI upgrade

Renovate can propose a new Claude Code, Codex or Antigravity release on any run. The [refresh workflow](../../.github/workflows/renovate-refresh.yml) validates the proposed version and passes it to [`agents-managed-sync`](../../tools/agents-managed-sync/) to regenerate the platform entries from the publisher. It runs the tests for both the tool and [`agents-managed`](../../crates/agents-managed/). [Roundhouse Bot](../../infra/README.md#roundhouse-bot) commits the result and requests auto-merge with that commit’s SHA. GitHub queues the PR once the required checks pass.

If the publisher hasn't released every platform yet, rerun the failed refresh when they're available. GitHub can keep auto-merge enabled across later pushes. Turn it off before pushing a fix if you want to review the result before it queues. The refresh workflow skips pushes by people, so [refresh the packages locally](../decisions/agent-cli-version.md#changing-a-pin) if the manifest still needs updating.

The bot’s push triggers the regular PR checks, including the scripted contracts for all three agents. Vendor trials remain manual. When a CLI changes behavior, document it in [Claude Code](claude-cli.md), [Codex](codex-cli.md) or [Antigravity](antigravity-cli.md). Update the binding as needed, refresh synthetic fixtures with the pinned package and run `cargo test --locked -p agents` to check the replays. Claude also has separate fixtures from `tools/smoke/capture_claude_fixture.py`.
