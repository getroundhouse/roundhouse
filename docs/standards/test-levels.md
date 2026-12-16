# Test levels

Where each kind of test goes, and the hub a test of the hub or the window runs on. How a test is written, and what it runs in, is in `docs/standards/testing.md`.

| Level | Tests | Where |
|---|---|---|
| A module | Its own rules, without a process or a socket. One that runs a program tests its rules without it, and starting, watching and stopping one against a stand-in | Unit tests |
| The hub | What the hub decides by itself, with stand-ins for its workers | Unit tests in `crates/hub/` |
| The agent adapter | Normalizing the CLI's captured output | `crates/agents/tests/` |
| The whole backend | What spans processes: restarts, crashes, a real worker, with a fake agent | `apps/daemon/tests/` |
| The window | Clicking and typing through to what's shown | `apps/desktop/tests/` |
| How each screen looks, the app icon, and what a ready board frames | That each still matches its approved image | `apps/desktop/tests/ui/gallery/`, `apps/mobile-ios/tests/ui/gallery/` and `design/boards/gallery.rs` |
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

- **A rule the hub decides by itself is a unit test in the hub,** on a hub from `hub_with_stand_in_workers`, whose stand-in answers as a worker would and says what it was asked.
- **The window is tested through its real UI,** by clicking and typing in the kit's headless windows, which keeps test code out of the product and catches what a picture can't, such as a click that does nothing.
- **A window test opens on `test-hub`, with `Ui::open_on` or `scripted_workspace`, or `Phone::open_on` on the iPhone, unless it needs real OS processes, real worktrees, PTYs, or iroh.** `test-hub` runs the real `hub::Hub` in memory with a fixed clock, an in-memory SQLite store, live host seams, loopback `github::StandIn` and `tool_sign_in::StandIn` servers, and `test-worker` over `tokio::io::duplex`. Use `hub.asked()` to inspect outgoing requests, `hub.wire()` to hold or refuse RPCs, `hub.on_prompt()` / `hub.queue_turn()` for scripted agent turns, and `direct_source(&hub)` or `HubBuild` for client settings and menu-bar state. Reserve `TestDaemon::new` for real daemon restarts or crashes, real setup scripts, real PTYs, real filesystem writes, or real iroh pairing. `tools/policy` keeps a list, for each app, of the UI test files allowed to construct a `TestDaemon`.
- **`test-hub` and `test-worker` are dev-only workspace crates, not runtime dependencies of any client or server.** Both build on Linux as well as Mac, so protocol or hub changes that break test harnesses fail CI on Linux too.
- **The gallery draws each screen from `test-hub`'s fixed clock and seeded data,** since a real daemon's IDs, times and timing differ from run to run, and a picture has to come out the same. What a picture shows, and how one is accepted, is in `docs/spec/README.md`.
