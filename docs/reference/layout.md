# Layout

A map for finding your way before reading code: the parts and what connects them, what each crate is, who owns each piece of state, and which kind each thing a hub holds is. `docs/principles/parts.md` has the rules the parts follow, and `docs/principles/layers.md` which crate can depend on which.

## The parts

```
 CLIENTS
 ┌─────────────┐  ┌─────┐  ┌────────────┐
 │ Desktop app │  │ CLI │  │ iPhone app │
 └──────┬──────┘  └──┬──┘  └─────┬──────┘
        └────────────┼───────────┘
  client-core: each hub's records, open sessions and open terminals, kept in sync
                     │
                     │  Each client dials the hub over iroh, on loopback or
                     │  through a relay. The hub admits it by its device key.
                     ▼
 HUBS: one client can connect to several
 ┌─────────────────────────────────────┐  ┌────────────────────────────┐
 │ Hub on your machine                 │  │ Hub on your own server     │
 │ owns workspaces, sessions and their │  │ same code and API, and its │
 │ event logs, in SQLite               │  │ own providers (not built)  │
 └────────┬────────────────────────────┘  └────────────────────────────┘
          │  provider protocol: JSON lines over stdio
          ▼
 PROVIDERS, children of the hub, which make and end instances
 ┌──────────────────┐ ┌───────────────┐ ┌───────────────┐ ┌──────────┐
 │ local (inside    │ │ Incus         │ │ EC2           │ │ your own │
 │ the hub for now) │ │ (not built)   │ │ (not built)   │ │          │
 └────────┬─────────┘ └───────┬───────┘ └───────┬───────┘ └──────────┘
          ▼                   ▼                 ▼
 INSTANCES, one per workspace, each running one worker
 ┌──────────────────┐ ┌───────────────┐ ┌───────────────┐
 │ a directory and  │ │ a VM, cloned  │ │ an EC2        │
 │ processes on     │ │ from a base   │ │ instance from │
 │ this machine     │ │ image on ZFS  │ │ an AMI        │
 └────────┬─────────┘ └───────┬───────┘ └───────┬───────┘
          └───────────────────┼─────────────────┘
                              ▼
 WORKERS  ──▶ Each worker dials the hub over iroh with its ticket. The local
              provider's workers dial on loopback. The provider stays out of
              the connection between the hub and the worker.
 ┌──────────────────────────────────────────────────────────────────────┐
 │ `roundhouse-worker worker`, one per workspace                        │
 │ git and the worktree, setup and archive scripts, files and diffs     │
 │ terminals, and agent adapters, such as `agents::claude`              │
 │ MCP on 127.0.0.1, forwarding `roundhouse` requests to the hub        │
 │ the hub's tool servers beside them, whose calls it passes on         │
 └──────────────────────────────────┬───────────────────────────────────┘
                                    │  stream-json or JSON-RPC over stdio
                                    ▼
 AGENTS
 ┌────────────────────────────────────────────┐  ┌──────────────────────────┐
 │ Claude, Codex or Antigravity CLI: your own │  │ other agents (not built) │
 │ install, settings, on the worker's machine │  │                          │
 └─────────────────────┬──────────────────────┘  └──────────────────────────┘
                       ▼
 MODEL PROVIDERS: Anthropic, OpenAI, Google, or a cloud's API
```

**[rRPC](../../crates/rrpc/README.md#unary-calls) makes one attempt per command.** [Client 7](../../crates/protocol/src/client/v7.rs) uses a dedicated connection. Client 6 can carry JSON control requests and records alongside it.

[Worker 7](../../crates/protocol/src/worker/v7.rs) carries calls in both directions on one connection per worker. After admission the hub uses rRPC for chats, worktrees, files, terminals and workspace operations. A worker uses the same connection to call tools on the hub. The hub recognizes a Worker 6 dial so it can ask the provider to end that worker.

The [JSON declarations](../../crates/protocol/src/rpc.rs) say which calls can be retried. Client 6 negotiates durable retries with the hub in Hello. Those retries reuse the operation ID across connections. The [hub](../../crates/hub/src/retries.rs) joins simultaneous attempts. Its [store](../../crates/hub/src/store/operations.rs) commits the receipt with the change so a replacement hub can recognize it.

## The crates

One Cargo workspace. Each crate's own doc comment says more.

The desktop app, iPhone app and CLI each own a Tokio runtime wrapped in [`client_dial::ClientRuntime`](../../crates/client-dial/src/runtime.rs). They pass a handle to shared code. [`client_core::runtime`](../../crates/client-core/src/runtime.rs) provides `spawn_owned` and `AppTasks`. The hub and worker each run through [`process::run_to_end`](../../crates/process/src/runtime.rs).

The worker opens the connection, then serves calls from the hub. `worker-endpoint` handles the first part. The worker executable hands the connection to `worker`, which serves the calls through `connection-rpc`. Each endpoint builds without the RPC runtime. The hub and worker build without the client crates except in tests.

```
crates/
  protocol/        The client, worker and provider protocols' types
  protocol-macros/ The attributes that generate typed dispatch from a protocol trait and encode numbered messages
  rrpc/            Public types and macros for typed calls and subscriptions
  rrpc-core/       Call types, dispatch and recovery contracts
  rrpc-macros/     Typed clients and handlers generated from service declarations
  rrpc-runtime/    Tokio sessions, call admission and command drains
  patching/        Making, reading and applying a patch of one file, with its lines matched exactly, what a save does to the file, and keeping an edit over another's change, for the app and the worker alike
  hub/             The hub
  hub-scheduling/  Decisions about the next prompt, the current run and what a chat shows
  hub-telemetry/   Ingestion, storage and retention of worker and client telemetry in DuckDB
  transcript/      The parts of a chat item and which words Find counts in each
  hub-transcript/  How the hub orders items in a chat and links each call to its result
  github/          The hub's calls to GitHub
  tool-sign-in/    The hub's signing in to MCP servers, as an OAuth client, and asking one for its tools
  tool-server-http/ Sending an MCP server a request, and reading its events, refusals and redirects, by the hub and the worker alike
  worker/          The worker
  worker-session/  The task that runs each chat on a worker and reports its progress
  agents/          An adapter for each agent's CLI
  providers/       The trait a provider implements, and the local provider
  connection-iroh/ Transport settings, hub addresses and the frames peers exchange as they connect over iroh
  connection-rpc/  Calls and subscription feeds on separate streams of an established iroh connection
  hub-endpoint/    The endpoints clients and workers dial a hub at, its key and address files, and the list of clients it admits
  hub-public/      The hub's public address: its keys and certificate, and the endpoint the gateway carries HTTPS to
  worker-endpoint/ How a worker connects to the hub named in its ticket and presents the ticket's secret
  public-address/  What a hub, the gateway and the certificate function agree on about the hub's public address: its name, its DNS record, the ALPN and the request that turns it on
  client-endpoint/ A device's key and the endpoints it uses to pair with a hub and connect to it
  process/         Starting, signalling and recording processes
  private-files/   Files and directories only their user can open
  client-core/     A client's connection, its copy of each hub's state and shared device state
  client-telemetry/ Routing to paired hubs and replay from a persistent SQLite queue
  client-dial/     Client runtime wrapper, connections over iroh, pairing and paired hub details
  local-hub/       Reaching a hub on this machine over iroh, and starting one, for the desktop app and the CLI, unless a service runs it
  telemetry-sdk/   Process setup, structured logging, OpenTelemetry instruments and exporters
  hint-words/      The words a dictation is biased toward, and what they were picked from
  kept-recordings/ The files a dictation someone chose to keep is written as
  client-transcript/ The visible part of a chat and its live writing, in GPUI
  client-ui/       What every app draws of workspaces and chats, such as their marks and a pull request's chip, in GPUI
  terminal-state/  The worker's copy of each terminal, on Ghostty's terminal core
  terminal-view/   A terminal, in GPUI
  code-view/       Lines of code, in GPUI: numbered, coloured, selected, copied and found in, alone or two side by side with what a host draws between them, for every place that shows them, and typed in where a host saves them
  image-view/      An image of any size, fitted or zoomed and moved, in GPUI
  look/            The design system: colours, type, sizes, components and icons
  dictation/       Speech to text on the device
  dictation-ui/    Dictation in a text field, in GPUI
  now-playing/     Pausing what's playing while dictating, on a Mac from inside perl
  fetching/        Downloading files over HTTP
  browser/         The hub's headless Chrome: downloading Chrome for Testing as Google's Stable channel moves, starting it, its debugging protocol over a pipe, and its private contexts and their tabs
  update-feed/     What a release adds to the update feed
  windows-resources/  The name and icon each Windows program carries, for their build scripts
  video/           Decoding the WebM videos agents make, with libvpx
  libvpx-build/    What video's build script compiles of libvpx, for a target
  waiting/         How tests wait
  release-guard/   Refuses release builds of shipped binaries when `testing` is enabled
  test-hub/        In-memory hub for tests and Mac design tools, with a fixed clock, SQLite and `test-worker`
  test-worker/     In-memory worker for tests, with worktree files, optional Ghostty terminals and scripted agents
  written-counts/  A count as a person reads it, whole or shortened, for every client and for look
  spec-screens/    Picture comparisons for the app and board galleries, and shared chat fixtures
  headless/        Drawing a view into a picture without opening a window on screen
apps/
  daemon/          `roundhoused`, the hub
  worker/          `roundhouse-worker`, one workspace and its helpers
  cli/             `roundhouse`, the command that installs, updates and stops the hub and pairs devices
  gateway/         `roundhouse-gateway`, the server Roundhouse runs to carry HTTPS to hubs at their public addresses
  certificate-function/  The AWS Lambda that sets the DNS records and gets the certificate for a hub's public address
  desktop/         `roundhouse-desktop`, the desktop app
  mobile-ios/      `roundhouse-ios`, the iPhone app
  microsandbox-provider/  `roundhouse-microsandbox`, the provider that runs each workspace in a microVM
design/boards/     Design boards by area and the `boards` command to check and draw them
tools/             Checks, builds and packaging, as `docs/reference/commands.md` lists
  distributions/   Release targets, programs, archive layouts, signing and smoke checks
  publish/         `cargo rh` builds, packages, checks, signs and publishes releases
  board/           The parts of a board and how to check and draw them
  board-files/     Finding each board and making it a Rust module for `boards`
  scenes/          App states that boards and galleries draw on a Mac
third_party/       Copies of other projects' code, as `third_party/README.md` says
```

## Who owns what

`docs/principles/state.md` has the rule and its test. This is where each piece of state ends up.

| Owner | What it owns |
|---|---|
| The hub | Sessions and their logs, workspaces, comments, proposals, waits, drafts, what's read, its settings, which instances it asked for, and each workspace's browser session, in memory only |
| A workspace's worker, and its machine | Running agents and terminals, and the worktree's files |
| A provider | Whether an instance exists, and whether it's running |
| A client | What's open and scrolled where, the app's settings and preferences, the window's place, dictation, and, of a sign-in to a tool server, what it's to, how it stands and what listens for where the browser is sent back, until it ends, and whether the hub knows the request to reload a chat's MCP server, once it has said it doesn't |
| Git and GitHub | Code, pull requests and CI |

## Which kind each thing a hub holds is

Everything a hub holds or serves, which of the four kinds in `docs/principles/serving.md` it is, where it's kept and how a client gets it. Something new takes its kind by the same test: the hub owns it, so it's a record, or the hub only observes it, so it's an observation. What an agent says in an event is the log's, so what the hub works out from it is a record, and what an agent says outside the log is an observation. For example, a session's status is worked out from its events, so it's a record, and how full its agent's context is comes in a report that isn't an event, so it's an observation.

A table named here is in the hub's database, except `facets`, `observed_workspace_lines`, `observed_workspace_changes`, `observed_referenced`, `observed_workspace_pull_request`, `observed_workspace_pull_request_detail`, `observed_workspace_repository_unseen`, `observed_repository_reach`, `observed_github_username`, `observed_github_app_said`, `observed_github_app_bot`, `observed_installed_on`, `observed_model_catalog`, `observed_account_identity`, `observed_account_limits`, `observed_session_context`, `observed_session_todos`, `observed_session_tool_servers`, `observed_session_cache`, `observed_wait_read` and `observed_github_profile`, which are in the cache file `github-cache.db`. Each is sent at the level its row names. A client following a level gets a list and then each change. The transcript follows the session’s records and observations through `ChatRecords.current` on Client 7. JSON consumers use `Subscribe`. On JSON connections the hub supports client versions 5 and 6. Both versions receive the same observations at each level.

### Sending a prompt

At [startup](../../crates/hub/src/run/startup.rs) the hub marks workspaces whose workers might still be running as disconnected before it [opens chats with unfinished work](../../crates/hub/src/hub/workspace_workers_v7/chats.rs). Each chat decides what to do as it opens. A saved prompt can start a worker without another client request. Where an earlier worker may still be running, the hub waits for it to reconnect or for its provider to confirm it has gone.

A [task for each chat](../../crates/hub/src/scheduling/owner.rs) on the hub decides when to send a saved prompt. It checks that the workspace still admits work in the transaction that records the handoff. The [workspace task](../../crates/hub/src/lifecycle/owner.rs) tracks setup, archive and restore attempts. A running setup holds prompts. Failure leaves a warning and releases them. Skipping setup names the attempt to end. Stopping a chat withdraws its pending prompts, keeps explicitly queued prompts and leaves setup alone.

The [worker task](../../crates/worker-session/src/session/owner.rs) takes delivery, control and Stop commands in order for each chat. A reply confirms admission. The [events subscription](../../crates/protocol/src/worker/sessions/service.rs) tells the hub what happened. The hub saves each event’s effects and its position in one transaction before acknowledging it. After a disconnect the hub catches up before deciding what can go next. A prompt whose delivery remains unconfirmed after the run ends needs a person to resend it.

### Reading a chat

[ChatViews.view](../../crates/protocol/src/client/chat_view/asking.rs) sends the chat’s current state and replaces it on each change. It tells the client what the agent is doing, which prompts are waiting and why. Lists and tools read a [summary](../../crates/hub/src/store/scheduling/summary.rs) saved with the schedule.

The [transcript reader](../../crates/client-core/src/client/open_session/source.rs) opens independent Client 7 subscriptions. [The hub](../../crates/hub/src/server/readers/stream.rs) sends live writing immediately. The first conversation window asks for 128 items and fills newest first. A move on the same reader carries a generation so a late delivery from a previous position can be discarded. The chat’s save sequence tells the reader how much of the log each delivery covers.

Conversation and diagnostics select their own index before taking the window. The client keeps the original places for scrolling. A hidden range counts as zero height even after the window moves on. Showing diagnostics brings the rows back for measurement.

`Transcripts.outline` follows prompt and compaction lines. Its first page fixes the cutoff while the client reads the remaining pages. The client applies later changes in order once the list is complete. A pending approval outside the window is read by its own sequence through `Transcripts.approval`. On a new connection the client requests the selected window and fresh lists. Each old subscription takes its pending deliveries with it.

The protocol’s `Call` and `CallOutput` describe what the agent asked for and what came back. Grouping, Find and drawing use the same [choice of presentation](../../crates/transcript/src/calls/command.rs). A command that only reads one file can appear as a file read. It keeps its command line if it runs in the background or has output in passages. Approval always shows the command the agent asked to run.

Expanding long output reads 256 KiB at a time. Each request has its own three-second timeout. Closing the output stops the download. A request already sent can finish, and reopening starts at the beginning.

Find returns counts in reading order, keyed by item. For long command output it returns each matching passage’s count, byte range and source event sequence. For proposal answers it returns the revision of the title it searched. The app checks that revision against the proposal in the chat’s records. The app locates the selected occurrence with the same [text rules](../../crates/transcript/src/lib.rs) as the hub. `Transcripts.find` reads bounded batches, proposal titles and output in one SQLite transaction. The transaction ends before rRPC sends the snapshot in pages. The live window keeps updating. After a change, stepping refreshes the count from the selected item and occurrence.

### Events and live snapshots

| What | Kind | Kept in | Sent by |
|---|---|---|---|
| A session's events, and the files and images they carry | Event | `events`, `command_output`, `attachments` and the attachment files | A session's level and log reads such as `SessionRead` |
| The order of a chat's items, the events that contribute to each and which calls are in a row | Derived in the event's transaction | `transcript_documents`, `transcript_items`, `transcript_calls` and `transcript_sources` | `Transcripts.follow` sends current writing first, then the window each reader chooses with `move_window` |
| A session's tail: what its agent and subagents are writing, its compacting, its retry of a failed request, what's said for it in conversation mode, and how far a device has read a reply out loud | Live snapshot | The hub's memory | A session's level, whole and then each change |
| What a terminal shows | Live snapshot | The worker, with the newest picture in the hub's memory | A terminal's level |

### Records

| What | Why it's the hub's | Kept in | Sent by |
|---|---|---|---|
| Repositories: name and checkout | Roundhouse added each | `repositories` | The hub's level |
| Active projects' IDs and names | Roundhouse adds projects and people can rename them | `projects` | The hub's level, on project records. Client 7 watches the sorted IDs and names through `Projects.summaries` |
| Which repository a project is, kept as the address a worker read once from its checkout's `origin` | Roundhouse's link | `repositories.url` | The hub's level, in the repository's `origin` |
| Workspaces: name, base, worktree's path, status, provider, instance, setup, ports, title, when made and archived | Roundhouse made each, and decides each | `workspaces` | The hub's level |
| The branch a workspace started on, and the branch an archived one had checked out | Roundhouse chose the first, and recorded the second as the worktree went | `workspaces.branch` | The hub's level |
| Which pull request is a workspace's, and the branch it was found on | Roundhouse's decision, from the workspace's branches and what GitHub says. Not decided again while its branches aren't known | `workspaces.pull_request_link` and `pull_request_branch` | The hub's level |
| A workspace's other worktrees: path, the branch it was made on, the session and agent that made it, status, when made | Roundhouse, which doesn't make any yet | `child_worktrees` | No client |
| A chat's title and saved choice for the next prompt | The hub keeps the picker choice and its origin | `chats`, including `composer` | The hub's level |
| A chat's prompts, their order, selection and delivery status | The hub records submissions and the worker reports which prompts the agent took | `scheduled_prompts` | `ChatViews.view` and a summary in `chats.queued` |
| The current agent, model, mode, effort and account placement | The hub applies a submitted choice between turns. The worker identifies the machine's login | `chat_execution` | The hub's level |
| Who started each workspace and session: the person, or another session's agent, with the call it started it by | Recorded as Roundhouse made each. NULL for the person, as for every one from before it was kept | `workspaces.started_by` and `chats.started_by` | The hub's level |
| A chat's status, newest reply and outcome, turn start, open approvals, background tasks, untaken prompts and queue hold | Derived from the schedule and log in the same transaction | `chats` | The hub's level |
| Whether the agent opened a conversation and what the current run can do | The agent reports both. Its capabilities expire with the run | `chat_execution.agent_opened` and `chat_execution.agent_capabilities` | The hub's level |
| A session's subagents | Worked out from its log, in the same transaction as the event | `subagents` | A session's level, listed and then each change |
| A session's follows of pull requests: what each follows them until, what it saw as it started, its deadline, how it's told and what it has told, how it ended, and, once it has, what it last read, frozen. And of the start of each workspace its agent started, until that workspace's chat has the prompt | Asked for by an agent, through its tools | `follows` | The hub's level, on the session's record, but for what each has told, which only the hub reads |
| What a workspace an agent started makes and sends: its chat's agent, model, effort and mode, and the prompt, until the prompt is queued | Asked for by an agent, through its tools | `workspaces.start` | No client. Only the hub reads it |
| Proposals, each revision, and the answers to them | What agents and people entered through Roundhouse | `proposals` and `proposal_revisions` | A session's level, listed and then each change. `Proposals.revisions` reads full revisions on demand. Each page uses the same proposal reference, including its record version. |
| Drafts: a session's composer and its answer to an approval, a comment on a workspace's diff, and the new workspace with its files | What a person typed | `chats.draft`, `chats.decision_draft`, `workspaces.comment_draft`, `new_workspace_draft`, `new_workspace_draft_files` and the files | The hub's level |
| Comments on a workspace's diff | What a person entered | `diff_comments` | The hub's level |
| The sidebar's sections, with their names, icons and order, and which workspaces are in each | People and agents arranged them | `sidebar_sections` and `sidebar_members` | `Sidebar.current` |
| Pinned workspaces | Chosen by a person | `sidebar_pins` | `Sidebar.current` |
| How far each chat is read, and when it and its workspace were last worked in | One person's, kept for them | `chats.read_seq`, and the `user_active_at_ms` of `chats` and `workspaces` | The hub's level |
| In conversation mode, which device has each chat's conversation, and how each reply read out ended | One person's, kept for them | `chats.conversation` and `replies_heard` | The hub's level, and a session's for the replies |
| Hub settings, each agent kind's default account, and whether Automatic puts its chats on accounts | Chosen by a person | `hub_settings` and `account_defaults` | The hub's level, on the settings' record |
| Machine providers, the hub default and each project's settings | Chosen by a person | `machine_providers`, `provider_configuration` and `project_machines` | The hub's level, on provider and project records |
| Which GitHub login a running worker uses across reconnects | Chosen at start or changed with Apply now | `worker_logins` holds the account ID or the choice of machine login. It holds no token. |
| The default GitHub account | Chosen in Git settings | `hub_settings` | The hub’s settings |
| A project’s GitHub account | Chosen in the project’s General settings, otherwise inherited from the hub | `projects.github_account` | The project record |
| The login assigned to a running worker | Chosen at start or when someone selects **Apply now**. The provider declares whether the machine supplies its own login. | `worker_logins` holds the account ID or machine choice | The worker’s link |
| Agents' accounts: the name a person gave one, its held login, its reserve and when it was last used | Roundhouse's, and what it holds | `accounts`, and the login files | The hub's level |
| GitHub accounts: the GitHub user each is, by its ID, its held login, and the app installation it is | Roundhouse's, and what it holds | `github_accounts`, and the login files | The hub's level |
| GitHub Apps, by their ID, with their keys and what each was made from | Roundhouse made each, through GitHub | `github_apps`, and the key files | The hub's level |
| Sign-ins with GitHub | Roundhouse's, so every client shows the same code | `github_sign_ins` | The hub's level |
| Tool servers: name, URL and how each knows the person, and which servers each project has | A person added each | `tool_servers` and `project_tool_servers`, and the files of their keys and sign-ins | The hub's level |
| Clients the hub admits by their keys: each key and the name it's listed under | A person or the client listed each, a device by pairing | `authorized-clients`, in the hub's data directory, with `authorized-clients.lock`, which is held while it changes | `Pairing.paired` |
| Paired devices: when each paired and was last seen | Roundhouse's, and what it holds | `paired_devices` | `Pairing.paired` |
| A workspace's open terminals | A person opened each. Kept while its shell runs | The hub's memory | The hub's level |
| Whether the hub is asking an agent which models it offers, and how that went | The hub's own work, which lasts only as long as the hub | The hub's memory, on the list of models' `ModelList` record | `AgentCatalog.current`, and `AgentCatalog.refresh` |
| The current or last failed update on a hub installed as a service, and the result of its latest feed check | The hub tracks its work until it restarts | The hub's memory, in `UpdateStatus` | `HubUpdates.current` |

### Observations

*Not built:* any observation but a workspace's lines added and removed, its changed files, its branches, which build its worker is, the release a hub would update to, what GitHub says of a chip's issue or pull request and of a workspace's pull request, whether the project’s GitHub account can push to a repository, what GitHub calls a GitHub account's user, what GitHub says of a GitHub App and where each of its installations is, what an agent offers, who an agent's account is, an account's usage limits, how full an agent's context is, its todos and its tool servers, what the API's cache holds of a conversation, and what each open wait last read, so each of the others is kept as its row says: as a record or a field of one, in GitHub's cache, which reaches a client with no revision, or not at all.

| What | Whose | Kept in | Sent by |
|---|---|---|---|
| A workspace's lines added and removed | Git's | The hub's memory and `observed_workspace_lines`, each with when it was read. The hub reads them from the worker as a turn ends in the workspace and as its branches move, and while a client follows the workspace its worker, if it's running, watches the worktree and sends them as they change. Forgotten as the workspace is archived | The hub's level, as an observation, listed and then each change |
| A workspace's changed files, each with its lines and version | Git's | The hub's memory and `observed_workspace_changes`, each with when it was read, from the same read as the lines, and current with them while watched. Forgotten as the workspace is archived. Not kept: the files past a summary's 5,000, and the diff. The worker reads those, and one file's diff, in pages, and the whole diff at once | The workspace's level, as an observation, listed and then each change. `WorkspaceChangedFiles`, `WorkspaceDiff` and `WorkspaceFileDiff` |
| How many files a workspace has uncommitted | Git's, as the workspace's worker counts them for a read of its pull request someone asked for | In the observation of how the workspace's pull request stands, below, as of the read that counted them | With that observation |
| A workspace's branches | Git's, as the workspace's worker watches them | The hub's memory, and `observed_workspace_branches`, current while its worker watches them and as of when it went otherwise, and forgotten as the workspace is archived. Nothing is added to `observed_child_worktree_branches`, which is forgotten with the workspace | The workspace's level, as an observation |
| Which build a workspace's worker is, while it's another than the hub's | The hub asks each worker for its build on connection, including after a restart, through [Worker.build](../../crates/protocol/src/worker/connection.rs) | The hub's memory while the worker is connected | The hub's level, as an observation |
| What GitHub says of an issue or a pull request: its summary, checks, stack, when a review last asked for changes and when it last left the merge queue, and its branch's rules for checks | GitHub's | The hub's memory and `facets`, each facet with when it was read, under one version | An issue's or pull request's level, and the hub's for a workspace's own pull request, with no revision, and `ReferencesRead` and `WorkspacePullRequest`. The rules only say which checks are required |
| What GitHub says of an issue or a pull request, as a chip draws it | Worked out from GitHub's | The hub's memory and `observed_referenced`, worked out from `facets` while a client follows it, and gone once `facets` forgets it | An issue's or pull request's level, as an observation |
| How a workspace's pull request stands: the pull request, its summary, and how far its worktree is ahead and behind | Worked out from git's and GitHub's | The hub's memory and `observed_workspace_pull_request`, worked out from the workspace's record, its branches and `facets` as any changes | The hub's level, as an observation |
| A workspace's pull request's checks, history and stack, of the head they were read at | GitHub's | The hub's memory and `observed_workspace_pull_request_detail`, worked out as the row above | The workspace's level, as an observation |
| That GitHub showed the project’s GitHub account no repository where a workspace's pull request would be | GitHub's | The hub's memory and `observed_workspace_repository_unseen`, for a workspace it ever showed none, as of the read that heard it. A read that fails for another reason leaves it | The workspace's level, as an observation |
| The pull requests each open wait watches, as last read | GitHub's, worked out from GitHub's part of the cache as each read of them ends | The hub's memory and `observed_wait_read`, as of the read. Forgotten as the wait ends, when its record takes it, and with its session | The session's level, as an observation, and in each answer to the agent |
| Whether the project’s GitHub account can push to a repository | GitHub's, as the hub checks with the project account’s login as it starts, as a worker reads the repository's address, as the selection or its login changes, and each half hour, or what the hub says without asking, as for one not on GitHub | The hub's memory and `observed_repository_reach`, as of GitHub's answer. Forgotten with the repository | The hub's level, as an observation |
| A GitHub account's username, name and email | GitHub's, as the hub asks with the account's login as it's connected, daily after, and at once when it doesn't know them, or with no login, by the user's number, where that login can't be used, and a day on once GitHub says it has no such user, or, for an app's installation, the app's bot, as its record says | The hub's memory, `observed_github_username` for the username and `observed_github_profile` for the name and email, as of the hub's read. Forgotten with the account | The hub's level, for the username, as an observation. The name and email reach no client, and go to workers as git's author for commits |
| What GitHub calls a GitHub App, its owner and its bot, and the user or organization an installation is on | GitHub's, as it says them as it makes the app, and as the app asks it with its key, as the hub starts, each day after and at once when the hub doesn't know them, its bot asked by the app's slug, and where each installation is as each look lists them, each minute | The hub's memory, `observed_github_app_said`, `observed_github_app_bot` and `observed_installed_on`, as of each read. Forgotten with the app, and with the installation's account. The number of what an installation is on stays on its account's row, `github_accounts.installed_on_id`, as what links it to GitHub's installation | The hub's level, as observations |
| Models and efforts by agent for static lists, by agent, service and account for direct calls, or by agent, provider, login and known CLI version for preflight | Static lists in the build, the model service for a connected ChatGPT plan, or the agent's CLI | Static lists stay in the build; dynamic lists live in the hub's memory and `observed_model_catalog`, as of the last answer, forgotten when their account, local CLI source, provider or CLI version changes | `AgentCatalog.current` |
| Who an agent's account is: its email, plan, model provider and how it's logged in | The provider's, read from the agent's login by a worker after each launch on a login on its machine | The hub's memory and `observed_account_identity`, as of the worker's read. Forgotten with its account | The hub's level, as an observation |
| An account's usage limits | The provider's, said by an agent in a report, which says only some at a time | The hub's memory and `observed_account_limits`, each limit with when it was heard, merged with what's kept as each report comes, and as of the newest. Forgotten with its account | `AccountLimits.heard` |
| How full an agent's context is, and its todos | The agent's, said in a report of the session's current run | The hub's memory, and `observed_session_context` and `observed_session_todos`, as of the report. Forgotten with its session | The session's level, as an observation |
| The agent's tool servers, including the built-ins, with their tools and icons | The agent reports its servers for the current run. The worker fills in definitions and icons from the servers' replies. The hub works out which to connect to again once the turn ends | The hub's memory, and `observed_session_tool_servers`, as of the report. Forgotten as the run ends, as another starts, and with its session | The session's level, as an observation |
| What the API's cache holds of a conversation | The provider's, said by an agent of each of its requests, and told as a request is made while the agent isn't working, as a turn ends, and as something empties it | The hub's memory, and `observed_session_cache`, as of the request, with whether the context is big enough to tell of. Forgotten with its session | The hub's level, as an observation |
| The release a hub installed as a service offers | The hub reads the update feed at startup and every 10 minutes after | The hub keeps the last successful reading and its archive details in memory | `HubUpdates.current` |
| GitHub's limit on each token | GitHub's | The hub's memory | No client |

### Read on request, and not kept

The hub reads these from a worker, or from its own machine, each time a client asks, and keeps nothing of them: one file's diff and the whole diff, the file list, a file's lines, a folder, the setup log, git's status for an archive, a terminal's rows and text, and who `gh` and the SSH key on the hub's machine are. It publishes what each kind of agent it runs offers in `AgentCatalog.current`, and answers from its memory with a code to pair a device, which it keeps only until the code expires.

Client 7 reads or watches the hub's process details and activity through `Hub.status`. The hub samples while watched and sends a whole reading when it changes. A status read or watch adds no requests to its own count.

[`Hub.restart`](../../crates/protocol/src/client/hub.rs) asks the hub to leave workers running. The hub waits for requests under way, and for setup scripts on workers it can reach. Then it drains client commands and finishes chat writes. The next hub waits for existing workers to reconnect and resumes unfinished work from the store. `Hub.shutdown` asks the hub to stop workers and their agents.

### What the hub keeps for itself, served to no client

| What | Kept in |
|---|---|
| The counters that revisions and run IDs come from | `counters` |
| The hub's ID, which it gives its providers | `hub_identity` |
| The instances it asked a provider for | `instances` |
| Each workspace's tools port, and each session's token for its tools | `tools_ports` and `tools_tokens` |
| Which login each run is under | `runs_under_logins` |
| Each request that made something, so one sent twice is answered the same | `client_request_id` of `workspaces`, `chats` and `diff_comments`, `events.client_msg_id`, and the ask keys of proposals |
| What a workspace is made from, and where its worker runs, as settled when it was made | `workspaces.repo_source` and `worker_environment` |
| Whether a repository's address is to be read from its checkout | `repositories.url_to_read` |
| The agent's conversation ID | `chat_execution.agent_session_id` |
| The chat's control state, handoff, answers owed to its agent, last reported execution and position in the worker's events | `scheduled_sessions` |
| The workspace's current setup attempt and progress through archive or restore | `workspace_progress` |
| When a session's draft was typed, so the newest typing wins | `chats.draft_typed_at_ms` |
| Where each attachment was put in the worktree, and whether a client added it | `attachments.placed_at` and `by_client` |
| Where each login and key is | `login_file` of `accounts` and `github_accounts`, `github_apps.key_file` and `made_from`, and `tool_servers.secret_file` |
| The sign-ins to tool servers in progress, and how the last renewal of each went | The hub's memory |
| What workers are sent for the tool servers, with their keys and access tokens, and which projects have each. Each worker has its project's in memory too | The hub's memory, worked out from `tool_servers`, `project_tool_servers` and the files of their keys and sign-ins |
| How each run has had each of its tool servers, and which of them it has been asked to connect to again and hasn't answered for | The hub's memory |
| The addresses of icons the servers offered a run | The worker's memory until that run ends. The hub receives the image, supplied inline or fetched without credentials or redirects over HTTPS from the server's own origin at a public address |
| How each worker has each tool server: its URL, and which change or sign-in what it's known by is from | The hub's memory, on the worker's link, from the sets it has applied |
| What each client shows of GitHub, and when the hub reads GitHub next | The hub's memory |
| The keys behind the hub's public address, its certificate, and when the hub last asked for DNS records | `public-address.json`, in the hub's data directory |
| The key that signs the hub's tokens for other services | `oidc-signing-key.json`, in the hub's data directory |
