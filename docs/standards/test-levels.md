# Test levels

Use the narrowest level that proves the behavior. See [writing tests](testing.md).

| Level | Tests | Where |
|---|---|---|
| A module | Its rules without processes or sockets. Use a stand-in to test starting, watching and stopping a program | Unit tests |
| Scheduling | Which prompt goes next and what the chat says it waits for | `crates/hub-scheduling/` |
| The hub | Transactions, reconnects and decisions that need a worker's reports | `crates/hub/` with stand-in workers |
| The worker and its agent | What reaches the agent and what comes back when calls race Stop | `crates/worker-execution/` |
| The agent adapter | Normalizing the CLI's captured output | `crates/agents/tests/` |
| The whole backend | Restarts, crashes and other interactions across processes, with a real worker and a fake agent | `apps/daemon/tests/` |
| The window | Click and type through the real UI in headless windows and check what appears | `apps/desktop/tests/ui/` and `apps/mobile-ios/tests/ui/` |
| App scenes, component sheets, icons and ready boards' frames | Each matches its approved picture | `apps/desktop/tests/ui/gallery/`, `apps/mobile-ios/tests/ui/gallery/` and `design/boards/gallery.rs` |
| Extra scenes for boards | Each draws and settles | `tools/scenes/` |
| The repo's rules | Dependencies, licenses, file length and lint inheritance, against the real dependency graph | `tools/policy/` |
| The guide's tool | That it publishes each page and refuses a link, heading or picture that isn't there, against made-up guides. CI's `guide` job builds the real one | `tools/guide/tests/` |
| The third-party tool | That it makes each copy in `third_party/` it pins and keeps its patches in step with it, against stand-ins for upstream's repository and this one | `tools/third-party-sync/tests/` |
| Publishing updates | That a release signs only a feed it computed, finishes after stopping partway, and reads back as apps would, against a directory standing in for the bucket | `tools/publish/src/release/tests/` |
| The command line as it's run | What `roundhouse` does that depends on the environment it's run in, such as one with no home named, with the built program in an environment the test makes. *Unconfirmed* | `apps/cli/tests/` |
| The hub's install script | That it installs the newest hub the signed feed lists and runs nothing else, against that directory, with stand-ins for the hub's build and `sudo`. By hand on a Mac, where only a notarized build passes. *Unconfirmed* | `tools/publish/src/release/tests/install/` |
| Dictation's hint words | Which terms each made-up case's field hints, against a baseline | `tools/dictation-eval/` |
| Dictation's model | How it hears real recordings, with hints and without, against a baseline, and how long it takes. By hand, with Core ML on a Mac, or with ONNX Runtime and the ONNX export on any machine | `tools/speech-eval/` |
| The browser | That Chrome for Testing looks ordinary to a page, keeps cookies to each context and off the disk, and writes no download. That a tab is read, numbered, clicked, typed in, scrolled and screenshotted, and a page can't send it to `file:` or `chrome:`. Run in CI and by `cargo test`, which fetches a missing build into `target/tmp/chrome-for-testing`. *Unconfirmed* | `crates/browser/tests/browser/real_chrome/` |
| An agent | That it behaves as Roundhouse expects when driven through its adapter, as the [agent contract tests](../reference/agent-contract-tests.md) check | `crates/agents-managed/tests/contracts/`, `crates/agents/src/conformance/` |
| The real CLI | That the fake agent is still honest. By hand, since it costs money | `tools/smoke/` |

- **Hold the step that can race.** In a [Stop test](../../crates/worker-execution/src/execution/tests/unconfirmed.rs), hold the handoff open, request Stop and let the answer arrive late. A test that waits for the agent to finish first misses the race.
- **Open window tests on [`test-hub`](../../crates/test-hub/src/lib.rs).** Use `Ui::open_on` or `scripted_workspace` on desktop and `Phone::open_on` on iPhone. Inspect requests with `hub.asked()`, hold or refuse calls with `hub.wire()` and script turns with `hub.on_prompt()` or `hub.queue_turn()`.
- **Reserve `TestDaemon::new` for tests that need real processes, restarts, crashes, setup scripts, worktrees, filesystem writes, PTYs or iroh pairing.** `tools/policy` lists which UI test files may start a daemon.
- **Both `test-hub` and `test-worker` build on Linux and Mac** so Linux CI catches breaks in the test harness.
- **Scenes need repeatable pictures.** Where a scene needs a hub, use `test-hub` with its fixed clock and seeded data. See `docs/spec/README.md` for gallery comparisons.
