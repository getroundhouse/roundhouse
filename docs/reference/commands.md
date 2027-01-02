# Commands

`docs/standards/merging.md` says which checks to run.

Building needs Zig 0.17 on the PATH, which builds Ghostty's terminal core: `brew install zig` on a Mac. Building for x86, on an Intel or AMD machine or with `cargo xwin` below, needs nasm on the PATH too, which assembles libvpx's fast paths for the `video` crate, and the build fails without it: `brew install nasm` on a Mac, `apt install nasm` on Ubuntu, and on Windows the `win64` ZIP from [NASM's releases](https://www.nasm.us/pub/nasm/releasebuilds/).

Cargo links with mold on Apple silicon Macs and on ARM64 and x86-64 builds for Windows with MSVC and Linux with glibc. Run `tools/ci/pinned-mold.sh` to install CI's version in `~/.local/bin` and put that directory first on the PATH. To install elsewhere, pass the directory as the script's argument. On Windows, run the script in Git Bash and make sure `mold-link.exe` is on the PATH in the shell that runs Cargo. Linux needs Clang too. iOS keeps Apple's linker.

The galleries need Git LFS, which holds the gallery's screens, as `docs/decisions/screens-in-lfs.md` says, and the worker's tests run it on images they commit to it: `brew install git-lfs`, then `git lfs install`, before cloning, or `git lfs pull` after. Without it the checkout has LFS's pointers in the images' place, and the gallery says so. A screen accepted on a machine without it is committed as the image itself, which `cargo test -p policy` refuses.

Packaging needs the .NET SDK and a compatible runtime for `vpk`. The .NET 10 SDK includes both. SDK 11 works with the .NET 10 runtime installed alongside it.

Run `cargo rh` from the repository root. [The release CLI](../../tools/publish/README.md) covers dirty builds, target names, signing and a local release with a test key.

A workspace in a microsandbox sandbox starts from a stock Ubuntu with none of this. Running `tools/sandbox/install.sh` there, as the sandbox's user, installs the packages CI's Linux jobs do, a C compiler, Rust, Zig, mold, `gh` and Git LFS, and fetches the screens.

```sh
cargo test --locked -p policy     # The repo's rules for code, dependencies and docs
cargo test --locked -p PACKAGE FILTER   # Tests whose names contain FILTER
cargo test --locked               # The backend, with a fake agent. Needs no GPUI
cargo build -p daemon -p worker-app && cargo run -p desktop --bin roundhouse-desktop -- --note "What to try"   # The app, hub and worker, which `cargo run` alone doesn't build. Its sidebar and title name this checkout and say the note
cargo run -p desktop --example look -- <workspace> diff --note "What it shows"   # The app, opened on a view, for screenshots
cargo test --locked -p desktop-scenes                # On a Mac, check that extra board scenes draw and settle

# Galleries run on a Mac, outside CI. See docs/spec/README.md for the approved pictures.
# Prefix a gallery command with ROUNDHOUSE_UPDATE_SCREENS=1 to update pictures. Changing a confirmed picture needs the owner.
# Each desktop gallery run draws up to 12 scenes at once, independently of --test-threads.
cargo test --locked -p desktop --test ui gallery     # Desktop scenes, component sheets and icons
cargo test --locked -p mobile-ios --test ui gallery  # Mobile scenes and component sheets
cargo run --locked -p boards -- gallery components/cards components/buttons   # Only the named boards, one or more
cargo test --locked -p boards gallery                # All ready boards and unused pictures across the gallery
cargo test --locked -p desktop --test ui gallery::clips:: -- --ignored   # Record clips in .context/clips/. For one clip, append its module and test name to gallery::clips::

cargo run -p guide -- OUT         # Builds docs/guide in a new directory. Fails on missing links or pictures
cargo run -p boards -- render components/chip-kinds OUT.png   # Draw a board on a Mac. Over an existing picture, report which elements changed
cargo run -p boards -- check components/chip-kinds   # Check a board and its scene names on any platform. See docs/reference/boards.md for reading a board
git rev-list --reverse main | sed -n 50p   # The commit a published version was built from, here 0.1.50's, which is the 50th on main
cargo rh version                  # Prints the commit's version. Needs the full Git history
cargo rh plan --version 0.1.42 --target linux-arm64   # Prints JSON. Omit --target for all five targets
cargo rh check                    # Checks each native release group without packaging or signing
cargo rh build DIR                # Builds the programs for this machine and writes floors.json beside them
cargo rh build --providers DIR    # Builds the providers and writes providers.json
cargo rh package --sign -         # On Apple silicon, builds and signs Roundhouse.app ad hoc in target/package
cargo rh package --target win-arm64 --prebuilt DIR   # On Mac or Linux, packages binaries built on Windows
cargo rh package --target linux-amd64 --prebuilt DIR # On Linux with squashfs-tools, packages Ubuntu 22.04 binaries
cargo rh package --providers DIR  # Packages a provider build separately
cargo rh smoke DIR --build VERSION --work WORK  # Checks the CLI, worker and hub in an isolated home
python3 -m unittest discover -s tools/package   # Checks the OpenSSL helper, Windows icon and ONNX Runtime fetcher
cargo run -p iphone -- install    # Builds the iPhone app, signs it for development, and installs and opens it on a phone. `-- upload` uploads it to TestFlight and waits for Apple to process it, as `apps/mobile-ios/README.md` says
cargo run --locked -p agents-managed-sync -- codex 0.177.4   # Refreshes the packages for one agent (claude, codex or antigravity) on every supported platform. Omit the version to use its current pin.
cargo run -p third-party-sync             # Brings each copy in third_party/<copy>/vendor, such as gpui-kit's, and its patches in third_party/<copy>/patches to the release it pins. `-- <copy>` brings only that one, `-- <copy> patch <name>` records a change, and `-- <copy> drop <name>` takes one out, as `third_party/README.md` says
docker run --rm -v "$PWD":/src -w /src rust:1.101.0 tools/libvpx-sync.sh   # Makes third_party/libvpx again for the libvpx release it pins: the commit the build fetches, each target's config and the licenses, as third_party/README.md says
tools/smoke/capture_claude_fixture.py   # After a CLI upgrade: re-capture its output, then run `cargo test -p agents`
cargo nextest run --locked -p agents-managed --test contracts   # The pinned harnesses against scripted models. Append scripted::codex::resume to run just that test
cargo run --locked -p agents --example conformance   # On Unix, inspect a local CLI or record fixtures. See docs/reference/agent-contract-tests.md for --cli, --out, --save and --paid
python3 -m unittest discover -s tools/title-eval   # Checks the automatic title replays offline
python3 tools/title-eval/run.py compare tools/title-eval/samples/*.jsonl   # Compares saved titles offline. See tools/title-eval/README.md to try another model or prompt
cargo test -p dictation-eval      # Scores which words each field that can be dictated into hints, for the made-up cases in tools/dictation-eval/cases/, against tools/dictation-eval/baseline.json
ROUNDHOUSE_UPDATE_EVAL=1 cargo test -p dictation-eval   # Accepts the scores now as the baseline, which a change to which words are hinted does, so its diff shows the cases that gained and lost
cargo run -p speech-eval --release -- run --out DIR   # Hears 300 Tech-Sentences recordings, 100 of LibriSpeech's and 96 sound-alikes with dictation's model on a Mac, with no hints, the terms said, and those among others, into DIR. About 10 minutes on an M4 Max, and it goes on where it stopped. `--clips N` hears N of each set, `--all` every clip, about an hour and a half, `--boost` tries another boost, `--model` takes an export's folder, such as the `out` folder `tools/nemotron-export` writes, rather than the pinned revision. It downloads the datasets, and the model unless given it, into ~/Library/Caches/roundhouse-speech-eval
cargo run -p speech-eval --release -- compare DIR   # Sets the run in DIR against tools/speech-eval/baseline.json, in Markdown, for the PR of a change to dictation. `accept DIR` makes it the baseline
cargo run -p speech-eval --release -- hear FILE...   # Hears WAV or FLAC files through dictation with its model on a Mac, and prints each one's live and final text. `--engine-only` hears each with the engine alone, live and then whole, rather than cut at its pauses, `--hint` adds a hint word and `--language en` chooses the language
tools/onnxruntime-fetch.sh        # Puts Microsoft's ONNX Runtime for this machine, at the version it pins, in a cache, checked by SHA-256, and prints the folder, for the ONNX encoder in `model-asr-nemotron`. A Mac, Windows and Linux on x64 or arm64. Given NuGet's runtime ID, such as `win-arm64`, it fetches that platform's, as the packaging scripts do
ROUNDHOUSE_ONNXRUNTIME=$(tools/onnxruntime-fetch.sh) cargo run -p speech-eval --release -- run --out DIR --engine onnx --model EXPORT   # Hears the clips with the ONNX export in EXPORT, its encoder run by ONNX Runtime on the CPU, as Windows and Linux will, rather than Core ML's. `hear` and `kept hear` take `--engine onnx` too. To set it against Core ML's, `accept` a Core ML run with `--baseline FILE`, then `compare` this one with the same `--baseline FILE`
ROUNDHOUSE_ONNXRUNTIME=$(tools/onnxruntime-fetch.sh) cargo run -p speech-eval --release -- time --engine onnx --model EXPORT --window 70/2/5 --precision int8 --threads 4   # Times dictation's engine as the app runs it, on Windows, Linux or a Mac, and prints a JSON line. It times loading it, a live window, encoded and decoded, and the offline pass of a 15 s piece, and gives the peak memory. A window has 160 ms at 70/2/5, for the engine to keep up. Each option is the app's unless given, and without `--engine onnx` a Mac times Core ML's export. It hears Tech-Sentences' clips, which it downloads into the cache
cargo run -p speech-eval --release -- kept hear RECORDINGS --out DIR   # Hears dictations someone chose to keep, in the `recordings` folder of the app's data directory, with dictation's model on a Mac, each with the hint words, boost and language it was heard with. `--boost` tries another boost, `--no-hints` none, and `--todays-words HUB_DB` the words today's picker gives each, from what its hint words were picked from and the chat in a copy of the hub's database, `hub.db` in its data directory. It goes on where it stopped. DIR is outside the repository, since it has what they said
cargo run -p speech-eval --release -- kept compare DIR [OTHER]   # Lists the kept recordings that the run in DIR wrote differently from the one in OTHER, or from what the app wrote. Nothing it lists goes in a PR but its totals
cargo run -p speech-eval --release -- kept sent RECORDINGS   # Sets what was sent against the kept recordings it came from, and lists those whose text was changed or left out, with how. It needs no model, and nothing it lists goes in a PR but its totals
cargo run -p sound --example hear -- [SECONDS]   # Hears the default microphone for SECONDS, 5 unless given, and prints whether the app may, the device, its rate and how loud each second was. It checks the microphone by hand on a platform, since CI has none
cargo run -p phonon --release --example say -- DIR "SENTENCE"   # Says it through the speakers with Phonon, from its files in DIR, as `phonon::MODEL` lists them, downloading the 65 MB first if they aren't there, and how fast it was. CI never runs it
cargo run -p speaking --release --example read -- DIR "TEXT" [--stop-after SECONDS]   # Reads it out a phrase at a time through the speakers, and prints how far it had been heard as each phrase played, and where a stop cut it. CI never runs it
cargo run -p conversation --release --example voice -- DIR "TEXT"   # Fetches Phonon's files into DIR if they aren't there, as conversation mode does the first time, then reads the text out through the join client-core reads with, and prints each update. CI never runs it
cargo run -p browser --example chrome_for_tests   # Brings the build of Chrome for Testing that the real browser's test starts, in `target/tmp/chrome-for-testing`, up to Google's Stable, and starts it once, as CI does before the tests. The test fetches the build itself when it's missing
cargo xwin clippy --workspace --locked --target x86_64-pc-windows-msvc -- -D warnings   # Windows, from a Mac: lints the product's code as built for it, and runs nothing. Needs cargo-xwin, LLVM and the rustup target
# Linux, with the pinned Zig and mold. rustup installs the nightly from rust-toolchain.toml on first use.
docker run --rm -v "$PWD":/src:ro -e CARGO_TARGET_DIR=/tmp/t -w /src rust:1.101.0 bash -ec '
  apt-get update -qq
  apt-get install -y -qq jq $(tools/ci/linux-packages.sh)
  tools/ci/pinned-zig.sh install /opt/zig
  tools/ci/pinned-mold.sh /usr/local/bin
  git config --global user.name t
  git config --global user.email t@example.com
  PATH="/opt/zig:$PATH" cargo test --locked
'
```

## The full checks

Linux needs the GPUI packages in [CI's package list](../../tools/ci/linux-packages.sh). On a Mac, `cargo test --workspace` includes all three galleries.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
CARGO_RESOLVER_FEATURE_UNIFICATION=selected cargo clippy $(tools/shipped-packages.sh) --locked -- -D warnings
cargo test --workspace --locked
```

## Run CI’s tests locally

[ci-tests](../../tools/ci-tests/) uses [cargo-nextest](../../.github/actions/nextest/action.yml). Choose `linux`, `macos` or `windows`. The name selects the suite. The local machine determines which platform-specific code compiles. Use the matching platform to reproduce CI.

```sh
cargo build --locked -p ci-tests
target/debug/ci-tests build linux
target/debug/ci-tests.exe list windows
target/debug/ci-tests run macos
target/debug/ci-tests run linux --repetitions 50 --filter 'package(daemon) & binary(e2e)'
```

`build` compiles the test binaries. `list` also discovers the tests without running them. `run` makes one pass by default. Use `--filter` to narrow any selection and `--repetitions` for 2 to 100 passes. A stress run prints the same summary as GitHub Actions.

The [platform selections](../../tools/ci/README.md#which-tests-run-on-each-platform) include two exceptions. An unfiltered Windows list or single pass includes doctests. The Mac tests that open apps have their own suite, `macos-apps`, which runs once.

To reuse the workspace build on a Mac, select tests with `--filter`. Cargo's `--test e2e` builds `windows-resources` only as a build dependency, without the line tables it gets in the full workspace tests. That changes the hashes of the daemon and worker builds even with workspace feature unification.

## Stress tests

Agents can run [Stress tests](../../.github/workflows/stress.yml) after a large refactor, to look for flaky tests on `main` or to check a fix. In GitHub Actions, choose **Run workflow** and select a branch. From a terminal, use a pushed branch.

```sh
gh workflow run stress.yml --ref main -f platform=linux -f repetitions=10
gh workflow run stress.yml --ref BRANCH -f repetitions=50 -f 'filter=package(daemon) & binary(e2e)'
gh workflow run stress.yml --ref BRANCH -f platform=all -f 'filter=package(agents-managed) & binary(contracts)'
```

The default is 10 passes on Linux. Choose 2 to 100 passes and a platform. Each job has a 150-minute limit. Use a [nextest filter](https://nexte.st/docs/filtersets/) to narrow the selection. A filter that matches nothing on a selected platform fails that job.

| `platform` | Tests repeated |
| --- | --- |
| `linux` | The Linux workspace suite |
| `macos` | Mac CI’s workspace selection, excluding galleries and the separate tests that open apps |
| `windows` | Windows CI’s packages, agent contracts, browser tests and selected daemon tests |
| `all` | All three selections in parallel |

Nextest finishes the remaining passes after a failure and marks the run as failed. The Actions summary and each job’s test log show how often each test failed. A separate table lists tests over 10 seconds. Slow passes alone leave a stress run green. Regular Linux and Mac CI still enforce the time limit.

### WindowServer ports during Mac stress tests

On macOS 27.3.1, reading the time since the last input with `CGEventSourceSecondsSinceLastEventType` uses WindowServer even in a process with no native window. Three isolated desktop tests added 15 Mach ports at the call. Ten seconds after exit, three remained above the starting count. Returning a fixed value instead left the count unchanged at the call.

Nextest starts a process per test per pass. Limiting parallelism leaves that total unchanged. Headless windows [default to no input reading](../../apps/desktop/src/machine.rs). Tests of idle time set it with [`last_input_was`](../../apps/desktop/src/last_input.rs).

To check a suspected increase, compare `top -l 1 -pid "$(pgrep -x WindowServer)" -stats pid,ports` before, during and after a few isolated tests. Other apps change the count too. A short sample can't establish how long a port stays allocated.

## A checkout's own data

Roundhouse can be developed from inside Roundhouse, so nothing run from a checkout can reach the installed app's hub. `cargo run` and `cargo test` use this checkout's own hub, in `.context/dev`, through `.cargo/config.toml`. A debug binary run directly uses `roundhouse-dev`, and only a release build uses the real data. Set `ROUNDHOUSE_HOME` and `ROUNDHOUSE_WORKSPACES` to choose another.

This checkout's tools write to four folders of `.context/`: `dev`, for its own hub's data and worktrees, `gallery`, for the screens and icons as the gallery last drew them, `clips`, for the clips as they were last recorded, and `site`, for the site as `tools/guide/README.md` builds it. Leave them to those tools: put nothing in them, and don't move or delete what's in them.
