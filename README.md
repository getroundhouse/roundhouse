<p align="center">
  <img src="apps/desktop/icons/idle.iconset/icon_128x128@2x.png" width="112" alt="">
</p>

<h1 align="center">Roundhouse</h1>

<p align="center">
  <b>Running many agents should feel calm.</b><br>
  A native Mac app that gives each coding agent its own workspace, so you can hand work over and know where it stands.
</p>

<p align="center">
  <a href="https://releases.getroundhouse.dev/channels/stable/Roundhouse-macos-arm64-Portable.zip"><b>Download for Mac</b></a>
  &nbsp;·&nbsp; <a href="#where-it-stands">Windows and Linux previews</a>
  &nbsp;·&nbsp; <a href="https://getroundhouse.dev">Website</a>
  &nbsp;·&nbsp; <a href="#get-started">Get started</a>
  &nbsp;·&nbsp; <a href="docs/guide/README.md">Guide</a>
  &nbsp;·&nbsp; <a href="docs/reference/layout.md">Architecture</a>
</p>

![A workspace in Roundhouse: its chat in the middle, the other workspaces on the left, and its files and pull request on the right](docs/spec/screens/conversation.png)

Give each task a workspace: its own git worktree, branch and chats, with an agent at work in it. Roundhouse shows which agents are working, which have finished and which are waiting on you, and takes each one's work from the first prompt to a merged pull request. The workspace is the unit of delegation, and the branch and pull request are the unit of integration.

**It's early.** Roundhouse runs on a Mac with Apple silicon, with first previews for Windows and Linux. By default, it [downloads and manages the CLIs](docs/guide/concepts/the-hub.md#agent-downloads) for Claude Code, Codex and Antigravity. On Local, you can [choose the system CLI](docs/guide/guides/choose-agents-and-machines.md#choose-where-work-runs) for each agent. The desktop can [connect to a paired hub on another machine](docs/guide/guides/connect-another-hub.md). More agents and cloud providers are designed for and not built. An app for iPhone and iPad, built from source, pairs with hubs, works in their chats and shows workspace diffs. [Where it stands](#where-it-stands) has the rest.

Roundhouse is named after the round building where a railway services its locomotives, each in its own stall around one turntable. Rail is the theme for naming, and the mark beside every workspace is a roundhouse seen from above.

## Why this exists

Running several agents at once works best when each one has its own workspace, and when the small day-to-day details are right. Conductor showed how good that can feel, and it's a big inspiration here. It no longer takes new users, and the alternatives tried don't fill the gap:

- None of the dozen options tried has quite the same mental model.
- None has all the small day-to-day features.
- Cloud and mobile are required, and existing options fall short there.

A web client isn't a target, since nothing depends on one, but nothing rules one out.

## What it does

- **One task, one workspace.** Each workspace gets a git worktree, a branch and ten ports. [Agents working together](docs/guide/concepts/orchestration.md) in the same workspace share files. You describe the task as you create the workspace, and the agent starts on it at once. A prompt sent while the workspace is setting up waits, then sends.
- **Quiet until it needs you.** Every workspace has a mark: a light while its agent works, red when it stopped short, and its pull request's colour. A name turns bright when there's a reply you haven't read, or an agent is waiting on you. Nothing else moves.
- **From the prompt to the merge.** [Preview an edit](docs/guide/guides/inspect-an-edit.md) in the chat or open the workspace diff from its filename. Switch to the file to edit it yourself. A bar above the changes says the first thing in the way of merging the pull request, and offers the one thing to do about it, such as Push, Fix checks, Resolve or Merge. Every row in the sidebar shows where its pull request stands.
- **Hand over the work.** Agents have full access, so one doesn't stall on a question while you're with another. When you'd rather see the route first, plan mode has an agent work out a plan, and ask before it changes anything. You can answer questions in the chat while the agent works. A tool that needs permission waits for you.
- [**Set a goal.**](docs/guide/guides/set-a-goal.md) In a Codex chat, use `/goal` to give Codex an outcome to work toward across turns. You can pause and resume it along the way.
- **Steer or queue.** `Enter` while the agent works sends a prompt it reads at its next chance. `Cmd-Enter` queues one for when it finishes. Stopping the agent holds the queue until you say go.
- **Agents outlive the app.** A hub, a process outside the app, owns every workspace and chat and runs the agents. Quit the app and they keep working, and queued prompts still send. On a Mac, allow [background activity](docs/guide/concepts/the-hub.md#background-activity-on-a-mac) first. An update restarts the local hub while running agents stay on the version they started with.
- **Your agent, your login.** It runs the Claude, Codex or Antigravity CLI on your Mac, with your login. There's no Roundhouse account. With a [connected ChatGPT plan](docs/guide/guides/connect-codex.md), the hub asks OpenAI directly which models and efforts you can choose. The app also checks for updates and, once you turn them on, downloads dictation's model and speech's voice.
- **See what's left.** For agents that report them, a ring beside Send shows how full the context is, and bars show what's left of your plan's limits.
- **The small things.** Workspace and chat titles come from the first prompt or the agent assigning the work. Roundhouse can [keep titles up to date](docs/guide/guides/keep-titles-up-to-date.md) as the work changes. Archiving keeps the branch and asks before stopping agents at work or discarding uncommitted changes. The Mac stays awake while agents work, and can sleep once they're only waiting on you.
- **Native.** Rust throughout: the app, the hub and the command line. The app is drawn on the GPU with [GPUI](https://www.gpui.rs), the toolkit Zed is built on, and has no web view.
- **Use your repository’s scripts.** Roundhouse reads setup and archive scripts from `.conductor/settings.toml` and sets the `CONDUCTOR_*` variables. You can [override either script for a project](docs/guide/guides/choose-agents-and-machines.md#run-a-script-on-every-provider) across all its providers.

<table>
  <tr>
    <td width="50%"><img src="docs/spec/screens/queued.png" alt="Three prompts queued above the composer while the agent works"></td>
    <td width="50%"><img src="docs/spec/screens/approval.png" alt="An agent in plan mode asking before it runs a command"></td>
  </tr>
  <tr>
    <td align="center">Prompts queued for when the agent finishes</td>
    <td align="center">An agent in plan mode, asking first</td>
  </tr>
</table>

How to use it, and what it does, is in the [guide](docs/guide/README.md).

## Get started

You need:

- A Mac with Apple silicon.
- Git. You can create a repository when you add a project.
- A login for your agent. Sign in through its CLI on the worker’s machine or connect Claude Code or [Codex](docs/guide/guides/connect-codex.md) in Settings → Agents. An added default takes priority over the machine’s login.
- GitHub's CLI, `gh`, for pull requests, with a GitHub account added in Settings → Git, or logged in. Everything else works without it.

Then:

1. [Download Roundhouse](https://releases.getroundhouse.dev/channels/stable/Roundhouse-macos-arm64-Portable.zip), unzip it, and move it to Applications. It's signed and notarized, and it updates itself on Stable. Choose Edge in **App settings → Updates** to get every change as it ships.
2. Click `+` below Search in the sidebar and choose `Add project`. Choose or create one or more repositories, then click `Add project` to confirm.
3. Click the `+` beside the project, or press `Cmd-N`, choose Claude, Codex or Antigravity, say what to work on, and press Return.
4. To review the changes, click a file in the sidebar on the right. If the sidebar is hidden, press `Cmd-Shift-B` to open it.
5. `Cmd-Shift-P` asks the agent for a pull request. From then on, the top of that sidebar says where it stands, and offers the next thing to do about it.

> [!WARNING]
> Every agent starts with full access. It can run commands and change files as you, including outside the worktree. An agent’s CLI may still ask before running a potentially destructive command. Only [Claude Code settings](docs/guide/reference/settings.md#agents) let you skip those checks. Press `Shift-Tab` to turn on plan mode, where the agent asks before making changes.

Roundhouse keeps its data in `~/Library/Application Support/roundhouse`, and puts Local worktrees in `~/roundhouse/workspaces` by default. [Choose a storage folder](docs/guide/guides/choose-local-storage.md) to keep new workspaces and managed clones on another drive. In the composer, [choose a level or model](docs/guide/guides/choose-a-model.md) for the next prompt.

| Key | Action |
|---|---|
| `Cmd-N` | New workspace |
| `Cmd-[`, `Cmd-]` | Back to the workspace shown before, and forward again |
| `Cmd-Option-Up`, `Cmd-Option-Down` | The workspace above, and below, in the sidebar |
| `Cmd-T` | New chat |
| `Cmd-Shift-T` | New terminal |
| `Cmd-W` | Close a chat, a terminal, or the file tab |
| `Cmd-Shift-[`, `Cmd-Shift-]` | Move between chats and terminals. `Ctrl-Tab` does too |
| `Cmd-F` | Find in the chat, or in a file's lines |
| `Cmd-B` | Show or hide the sidebar |
| `Cmd-Shift-B` | Show or hide the diff |
| `Cmd-Shift-P` | Ask the agent for a PR |
| `Cmd-Enter` | Queue a prompt for when the agent finishes |
| `Cmd-Shift-A` | Archive the workspace |
| `Cmd-Shift-U` | Mark the workspace read, or unread again |
| `Cmd-.` | Stop the agent's turn |
| `Shift-Tab` | Turn plan mode on or off in the composer |
| `Cmd-,` | Open Settings |

On Windows and Linux, `Ctrl` takes the place of `Cmd`. In a terminal, every key goes to its program but the app's on `Cmd` on a Mac and on `Ctrl-Shift` on Windows and Linux, and `Ctrl-Tab` on both, so `Ctrl-Shift-W` closes a terminal there.

### From a terminal

The `roundhouse` command is inside the app. It installs a hub as a service, on a server with nobody logged in, updates and stops it, and pairs devices with it.

```sh
alias roundhouse=/Applications/Roundhouse.app/Contents/MacOS/roundhouse
roundhouse --help
```

## Where it stands

| | |
|---|---|
| **Mac** | Built, for Apple silicon. |
| **Agents** | Claude, Codex and Antigravity, through their CLIs. Before the first prompt the hub looks up models and efforts through your connected ChatGPT plan (for Codex) or each agent’s CLI. All three integrations are exercised on macOS. |
| **Hub** | Runs on your machine and can be controlled from another paired desktop. Cloud providers, with workspaces in VMs or sandboxes, are designed for and not built. |
| **iPhone and iPad** | Built from source with Xcode, and not on the App Store: it pairs with hubs, switching between them as the desktop does, lists a hub's workspaces, works in their chats, [sends photos](docs/guide/guides/send-photos-on-iphone.md) and [shows their diffs](docs/guide/guides/review-its-changes.md#on-an-iphone-or-ipad). An iPad shows the phone's screens, at its own size. `apps/mobile-ios/README.md` says how to build it. |
| **Windows** | First-class, after the Mac and Linux, and a first preview for now. Download the installer for [amd64](https://releases.getroundhouse.dev/channels/stable/Roundhouse-win-amd64-Setup.exe) and [ARM64](https://releases.getroundhouse.dev/channels/stable/Roundhouse-win-arm64-Setup.exe). It's unsigned, so Windows warns about it, and the only checks that run on Windows are a lint, a hub starting and stopping, and a workspace's agent carrying on as the hub restarts. |
| **Linux** | First-class, after the Mac, and a first preview for now. Download the AppImage for [amd64](https://releases.getroundhouse.dev/channels/stable/Roundhouse-linux-amd64.AppImage) and [ARM64](https://releases.getroundhouse.dev/channels/stable/Roundhouse-linux-arm64.AppImage). Make it executable and open it, and it updates itself. It needs glibc 2.35 or newer, as on Ubuntu 22.04 and later, Vulkan and FUSE. The only checks that run on Linux are the tests and a hub starting and stopping. |

What's left is on GitHub: [issues](https://github.com/getroundhouse/roundhouse/issues) for features, bugs, flaky tests, tasks and questions, and [milestones](https://github.com/getroundhouse/roundhouse/milestones) for the build order.

## How it fits together

```
 Desktop app      CLI      iPhone app
      └────────────┼────────────┘
                   │
                  Hub       Owns workspaces, chats and their logs, in SQLite
                   │
                Workers     One per workspace: git, the worktree, scripts and diffs
                   │
                Agents      Claude, Codex or Antigravity CLI
```

- **A hub owns the state.** Clients only talk to hubs, and only draw what a hub has recorded, so every client shows the same thing, and agents carry on with none open.
- **A worker does the work,** one process per workspace.
- **A provider gives a hub somewhere to run workers.** This Mac is one, and no provider is special, so a workspace in a VM or a cloud sandbox changes where its worker runs and nothing else.

[`docs/reference/layout.md`](docs/reference/layout.md) has a map of the parts, [`docs/principles/`](docs/principles/) the rules they follow, with what isn't built marked, and [`docs/decisions/`](docs/decisions/README.md) why each large choice was made, such as [building on GPUI](docs/decisions/gpui-not-web-view.md).

## Working on Roundhouse

It needs Rust, through [rustup](https://rustup.rs), which installs the version `rust-toolchain.toml` pins, and [Zig](https://ziglang.org/download/) 0.17 on the PATH, which builds Ghostty's terminal core. Building for x86 needs [nasm](https://www.nasm.us) on the PATH too, which assembles the video decoder's fast paths. On a Mac, `brew install zig nasm` has both. The gallery's screens, which the galleries check the app against, are in [Git LFS](https://git-lfs.com), so install it and run `git lfs install` before cloning, or `git lfs pull` after.

On Apple silicon Macs, Windows with MSVC and glibc Linux, run [`tools/ci/pinned-mold.sh`](tools/ci/pinned-mold.sh) to install the mold linker and put `~/.local/bin` first on your PATH. Run the script in Git Bash on Windows. Linux needs Clang too, and [the build commands](docs/reference/commands.md) list its other packages.

```sh
cargo build -p daemon -p worker-app && cargo run -p desktop --bin roundhouse-desktop -- --note "What to try"   # The app, hub and worker, with your changes
cargo test                 # The backend, with a fake agent. Runs on Linux too
cargo test --workspace     # Also the transcript and the desktop app's UI tests
```

A build from a checkout keeps its own hub and data, in `.context/dev`, and can't reach the installed app's. So Roundhouse can be worked on from inside Roundhouse, which is how it's built: most of its code is written by agents, each in a workspace here.

- [`AGENTS.md`](AGENTS.md) has the rules for working here, for people as much as for agents, and [`docs/reference/commands.md`](docs/reference/commands.md) has every command.
- [`docs/README.md`](docs/README.md) lists the docs, and [`docs/standards/documentation.md`](docs/standards/documentation.md) says what goes in a doc and what goes on GitHub.
- [`docs/guide/`](docs/guide/README.md) is the product doc, written for people using Roundhouse. Tests cover detailed behaviour. The [galleries](docs/spec/README.md) compare drawings of the app and its components with approved pictures.

### Going back a version

An older version can't open a database that a newer one has migrated, so before migrating, the hub saves a copy in `backups/` in its data directory, named for the schema version it holds. To go back past a migration:

1. Quit the app to prevent it from starting a replacement hub. Then run `roundhouse hub stop` with the build that came with the running hub.
2. Install the older version before starting the hub again, or the newer hub migrates the copy again.
3. In the data directory, delete `hub.db-wal` and `hub.db-shm`, then copy the newest backup over `hub.db`, keeping the backup.

Anything recorded since the copy is lost.

## Contributing

Roundhouse is a community project, so issues are welcome from anyone: a bug, with the build shown at the bottom of the sidebar or in About Roundhouse, or something that's missing. Before a pull request that's more than a small fix, open an issue, since what the product does and how it looks are settled there first, as [`docs/standards/documentation.md`](docs/standards/documentation.md) says. [`docs/standards/pull-requests.md`](docs/standards/pull-requests.md) says how a pull request is written.

## License

Apache-2.0, in [`LICENSE`](LICENSE), so anyone can use, change and build on it. It's the license GPUI uses, and it has each contributor grant the patents their contribution uses.
