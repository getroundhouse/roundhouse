# Conformance

How a version of an agent's CLI is checked against what Roundhouse needs of it, by playing scenarios through its adapter, and how to play them.

A scenario is the same whatever it's played against: the steps a driver takes, driving the agent through `AgentProcess` as the worker does, and checks of what the adapter made of the trial, in Roundhouse's terms, such as a command call's `CallKind` rather than the CLI's name for its tool. Each agent's binding gives each scenario a script, which says what the scripted model replies. A trial plays a scenario once, against one of two models:

| Against | What the CLI talks to | Costs | Its capture |
|---|---|---|---|
| The scripted model | A stand-in for the model's API on 127.0.0.1, whose every reply the script makes | Nothing, and it goes the same way every time | A fixture, which `cargo test` replays |
| The real model | The real API, on the binding’s selected small model | Billed by the provider | Never kept, since it says what the account is and has used |

A scenario played against both checks that the script does what a real model does, closely enough that the checks hold on both. One only a script can make happen, such as a model that thinks on cue, is played only against the scripted model.

Every trial whose steps all ran is also checked against the capability laws. The driver keeps a log as a hub would, numbered as a hub numbers it: each prompt and decision, recorded before it's sent, each launch and exit, and each of the agent's events under its run. `capability::laws` then checks that log against what each run claimed, as its `AgentProcess` says, so a trial fails when the adapter settles something twice, ends a turn with one of its requests open, or records something its run doesn't claim.

## Playing them

```sh
cargo run -p agents --example conformance                    # Every scenario, against the scripted model, on a locally installed CLI
cargo run -p agents --example conformance -- --paid          # Then each that plays there, against the real model
cargo run -p agents --example conformance -- --save          # Keeps each passing scripted trial's capture as its fixture
cargo run -p agents --example conformance -- --out .context/conformance plan_approved   # Keeps a scripted trial's fixture, failed or not, and what the model was asked
cargo test -p agents --test claude conformance               # Replays the fixtures through the adapter, with no CLI
```

The runner looks for a locally installed CLI. Use `--cli PATH` to run both models’ trials on a specific executable, such as [the one a worker downloads](../decisions/workers-fetch-agent-clis.md). Names after the options play only those scenarios.

### Choosing a CLI package

The CLI's version alone can't identify what a trial ran. On an Apple silicon Mac, Codex 0.177.4 copied alone printed the expected version and completed a turn, but `plain_turn` failed because the CLI couldn't start `codex-code-mode-host`. Adding that executable beside `codex` let the command run.

- **Claude Code.** Anthropic's [signed manifest](https://code.claude.com/docs/en/setup#verify-the-manifest-signature) gives the size and SHA-256 of each platform's executable. For [2.1.347](https://downloads.claude.ai/claude-code-releases/2.1.347/manifest.json), the [compressed files](https://downloads.claude.ai/claude-code-releases/2.1.347/manifest.zst.json) have separate checksums. Check the executable after decompression. The [installer](https://claude.ai/install.sh) fetches the latest CLI to perform the install even when asked for a particular version. The scripted trial sets [`DISABLE_AUTOUPDATER=1`](https://code.claude.com/docs/en/setup#disable-auto-updates).
- **Codex.** In [0.177.4](https://github.com/openai/codex/releases/tag/rust-v0.177.4), `codex-package_SHA256SUMS` covers `codex-package-<target>.tar.gz`. Keep the [package directory](https://github.com/openai/codex/blob/rust-v0.177.4/scripts/codex_package/README.md) intact and pass the path to `bin/codex`. The [single executable can list models but fail to run a command](codex-cli.md#code-mode-and-commands). The `plain_turn` scenario checks the command's output.
- **Antigravity.** Google's [Unix](https://antigravity.google/cli/install.sh) and [Windows](https://antigravity.google/cli/install.ps1) installers read a manifest for the target. Its URL stays the same across updates. Save the URL **inside** the manifest, which names the build, and the accompanying SHA-512. For 1.5.32 the digest covers the archive on macOS and Linux, and the executable on Windows. The Unix installer extracts `antigravity` and names it `agy`. Google documents [`AGY_CLI_DISABLE_AUTO_UPDATE=true`](https://antigravity.google/docs/cli/troubleshooting/#resolve-self-updater-locks-and-failures) to disable background updates.

## Captures and replays

A trial captures each launch of the CLI, with what it was launched with, each line the adapter writes to the CLI and reads from it, in the order it did, and each exit. The adapter tells them to a tap the trial gives it, through its `spawn_tapped` entry point, which only a `testing` build has. A step that waits for something only the CLI's world shows, such as a file a command makes as it starts, adds where it saw it. A fixture is a scripted trial's capture, with what changes every trial though nothing else does made the same: the scratch directory is named `/scratch`, each UUID is numbered in the order it first appears, with each kind of request the adapter makes by itself given its own range, Claude’s reported times are zeroed and its plan files are named by order. Codex captures keep native durations and terminal IDs. A Claude fixture captured again therefore differs only where the CLI or the adapter did something else, which includes where and how often the adapter asks by itself, and what the CLI's context held when it answered.

A replay plays the same scenario through the adapter's own process code, with a stand-in for the CLI: a script that hands the adapter's arguments, stdin and stdout over to a replayer, which writes what the CLI wrote. Wherever the adapter wrote a line in the capture, the replayer waits until it writes the same line again, but for the IDs it makes afresh each time, such as a prompt's, which it maps to the ones in the capture. What the adapter asks by itself, as when a turn ends, it answers whenever it comes, as the CLI answered it in the capture. A step that waited on the world waits until the replayer has written all that came before where it saw it.

So a replay fails when a scenario's check doesn't hold of what the adapter made of the CLI's output, and when the adapter launches the CLI with other arguments, writes a line the capture doesn't have, doesn't write one it does, or writes one otherwise.

## Claude's binding

`claude::conformance` has Claude's scripted model, a stand-in for the Messages API, each scenario's script, and what a replay needs to know of stream-json. A trial plays on Haiku, the cheapest model, by its full ID, since by its alias a plan comes from Sonnet, as the plan-mode row of `docs/reference/claude-cli.md` says, and at the lowest effort.

A scripted trial's CLI is kept from this machine:

- It runs under macOS's `sandbox-exec`, so a scripted trial needs a Mac. The sandbox lets it reach the scripted model's port and nothing else, not even a Unix socket, such as another Claude session's, and it can't make one. It can neither look up, list, read nor write anything in this machine's home, the home itself included, but for reading the CLI. Outside the home it can read what this machine lets it, such as the managed settings an administrator puts there, which it still follows, and write what this machine lets it, such as its scratch directory.
- The example plays scripted trials in a separate process, whose environment holds only what the CLI and its tools need to run, such as `PATH`, and it refuses any other.
- Its home and `CLAUDE_CONFIG_DIR` are a scratch directory, and so is its project, a git repository outside every checkout, so it finds no repository's instructions. It signs in with a key that's no one's, and `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC` turns off what it fetches and reports as it starts.

A trial against the real model isn't sandboxed. It uses this machine's login, settings and environment, but for a parent Claude session's variables, which the example takes out of its environment as it starts, and removes the conversation and the plans it leaves in `~/.claude`. With `ROUNDHOUSE_CONFORMANCE_TOKEN` set to a token `claude setup-token` made, it signs in with that, and keeps to its own home and config directory, though it still has the rest of this machine's environment.

## Codex's binding

Codex and Antigravity play a trial the same way, live or replayed, with `conformance::json_rpc`. Each binding gives only what's particular to its agent as a `JsonRpcAgent`: its scripted model, how its CLI is prepared, what its fixtures call the scratch directory, and what a trial on the real model leaves to remove.

`codex::conformance` uses the same scenarios and replay driver, with an HTTP Responses stand-in and native app-server JSON-RPC captures. Select it with `cargo run -p agents --example conformance -- --agent codex`; `--save` records synthetic fixtures and `--paid` also uses the worker machine's Codex sign-in, on `gpt-6-luna` at Low effort. Real captures are never saved, and a real trial deletes its own native thread when it finishes.

Scripted trials use a scratch project and separate `HOME` and `CODEX_HOME`. On macOS, `sandbox-exec` denies outbound traffic except the scripted model's loopback port, and denies the user's home except the installed CLI's directory. Fixtures cover native text, tools, reasoning summaries, resume, cancellation and plan approval; `cargo test -p agents --test conformance codex` replays them without the CLI. The [adapter tests](../../crates/agents/src/codex/tests/plans.rs) check that a plain reply in plan mode ends the turn without asking for approval.

## Antigravity's binding

`antigravity::conformance` uses the same scenarios and replay driver, with a loopback Gemini `streamGenerateContent` SSE stand-in and ACP JSON-RPC 2.0 captures. Select it with `cargo run -p agents --example conformance -- --agent antigravity`; `--save` records synthetic fixtures and `--paid` also uses the worker machine's Antigravity sign-in, on `gemini-4-hydrogen` at Low effort, removing each trial's local conversation files under `~/.gemini/antigravity-cli/` when `Options.home` is set.

Scripted trials use a scratch project, a scratch `HOME`, `GOOGLE_GEMINI_BASE_URL` pointed at the loopback stand-in, a synthetic `GEMINI_API_KEY`, and proxy variables pointed at a refusing loopback port with `127.0.0.1` and `localhost` bypassing them via `NO_PROXY`. Fixtures normalize scratch paths, local ports, UUIDs and `Created At:`/`Completed At:` tool timestamps, and `cargo test -p agents --test conformance antigravity` replays the scenarios without the CLI.

## After a CLI upgrade

Renovate can propose a new Claude Code, Codex or Antigravity release on any run. The [refresh workflow](../../.github/workflows/agent-update.yml) uses [`agents-managed-sync`](../../tools/agents-managed-sync/) to read the proposed version and regenerate the platform entries from the publisher. It runs the tests for both the tool and [`agents-managed`](../../crates/agents-managed/). [Roundhouse Bot](../../infra/README.md#roundhouse-bot) commits the result to the same branch. GitHub queues the PR once the required checks pass.

If the publisher hasn't released every platform yet, rerun the failed refresh when they're available. If the update needs a fix, push it to the same PR. Turn off auto-merge first if you want to review the result before it queues. The refresh workflow skips pushes by people, so [refresh the packages locally](../decisions/agent-cli-version.md#changing-a-pin) if the manifest still needs updating.

CI replays existing fixtures. It doesn't run the new CLI through these scenarios before merging.

Play the upgraded agent's scenarios against its scripted and real model with `--agent claude`, `--agent codex` or `--agent antigravity`. Record native behavior changes in `docs/reference/claude-cli.md`, `docs/reference/codex-cli.md` or `docs/reference/antigravity-cli.md`, and adapt the binding when Roundhouse should follow them. For a Claude upgrade, also run `tools/smoke/capture_claude_fixture.py`, since its other fixtures come from that tool. Once the scenarios pass, `--save` refreshes synthetic conformance fixtures, and `cargo test -p agents` checks all three adapters without a paid model.
