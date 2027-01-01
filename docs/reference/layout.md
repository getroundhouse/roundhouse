# Layout

Find the crate, table or subscription behind a feature. See [the parts and their boundaries](../principles/layers.md) for what each part does and may depend on.

## The parts

```
Desktop, iPhone or CLI
    │  iroh
    ▼
Hub ──▶ Local provider in the hub, or a provider program such as Microsandbox
    ▲       │
    │       │  starts a worker on the local machine or in a provider instance
    │       ▼
    └──── Worker ──▶ Agent CLI ──▶ Model provider
    iroh    │
            └──────▶ Worktree, scripts and terminals
```

A client can connect to several hubs. Each hub admits clients by device key and gives each worker a ticket to connect back directly. The hub can run on another computer.

The [hub](../../crates/hub/src/run/startup.rs) runs the local provider in process. It talks to [provider programs](../../crates/hub/src/provider_set/configuration.rs) over stdin and stdout using [Provider 1](../../crates/protocol/src/provider/mod.rs) (JSON) or [Provider 2](../../crates/protocol/src/provider/v2.rs) (rRPC).

Each workspace has one worker. It runs Claude Code, Codex or Antigravity and forwards Roundhouse tool calls to the hub. Local workers can use a [managed or system CLI](../guide/guides/choose-agents-and-machines.md).

[Client 7](../../crates/protocol/src/client/v7.rs) and [Worker 8](../../crates/protocol/src/worker/v8.rs) use [rRPC](../../crates/rrpc/README.md). The worker and hub make calls in both directions over one connection. See [the version exceptions](../principles/versions.md#exceptions) for upgrades that stop older workers.

Client 6 uses JSON alongside Client 7. For [retryable calls](../../crates/protocol/src/rpc.rs), the [hub](../../crates/hub/src/retries.rs) joins concurrent attempts by operation ID. The [store](../../crates/hub/src/store/operations.rs) commits the receipt with the change.

## The crates

The apps use [ClientRuntime](../../crates/client-dial/src/runtime.rs). The hub and worker use [run_to_end](../../crates/process/src/runtime.rs). See [concurrency](../standards/concurrency.md) for task ownership and shutdown.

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
  worker-execution/  The task that runs each chat on a worker and reports its progress
  agent-interface/ Model source type, commands and observations shared by adapters and their callers
  agents/          An adapter for each agent's CLI
  agents-managed/  Installing and launching the pinned agent CLIs
  providers/       The trait a provider implements, and the local provider
  connection-iroh/ Transport settings, hub addresses and the frames peers exchange as they connect over iroh
  connection-rpc/  Client 6 JSON calls and feeds
  hub-endpoint/    The endpoints clients and workers dial a hub at, its key and address files, and the list of clients it admits
  hub-public/      The hub's public address: its keys and certificate, and the endpoint the gateway carries HTTPS to
  aws-sts/         Exchanging a token the hub signed for short-lived AWS keys, by the worker for a workspace and by the hub to test a role
  credential-command/  How a program the worker started gets a credential from it, by running one of its hidden commands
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
  hub-launcher/    Source of the fixed launcher that launchd runs on a Mac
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
  board/           Board parts, the scene catalog and how to check and draw boards
  board-files/     Finding each board and making it a Rust module for `boards`
  desktop-scenes/  Desktop gallery, extra board scenes and controls for desktop UI tests
  mobile-scenes/   Phone and tablet scenes for the gallery and boards
third_party/       Copies of other projects' code, as `third_party/README.md` says
```

## Who owns what

[State ownership](../principles/state.md) and [what the hub keeps](../principles/what-the-hub-keeps.md) explain the tables below. The hub keeps durable records in its database and process-lifetime records in memory. The disposable [observation cache](../../crates/hub/src/cache_file/mod.rs) uses `github-cache.db`.

### Sending a prompt

| Question | Start here |
|---|---|
| What can run after a restart? | [Startup](../../crates/hub/src/run/startup.rs) and [chats with unfinished work](../../crates/hub/src/hub/workspace_workers_v7/chats.rs) |
| Can this workspace admit work? | [Setup, archive and restore](../../crates/hub/src/lifecycle/decision.rs) |
| Which prompt goes next? | [Scheduling](../../crates/hub-scheduling/src/decision.rs) and [the chat task](../../crates/hub/src/scheduling/owner.rs) |
| Did the agent take it? | [Worker events](../../crates/protocol/src/worker/executions/events.rs), [recording outcomes](../../crates/hub/src/store/scheduling/outcomes.rs) and [when to resend](../decisions/prompt-delivery.md) |

### Reading a chat

| What the client needs | Source |
|---|---|
| Workspace directory, badges and chat tabs | [Workspaces.list](../../crates/protocol/src/client/workspaces.rs) and [Chats.list](../../crates/protocol/src/client/chats.rs). A directory watch keeps GitHub summaries current. An edit to workspace metadata reuses the chat activity already in the directory |
| Selected workspace, running setup attempt, diff comments and GitHub observations | [Workspaces.detail](../../crates/protocol/src/client/workspace_detail.rs). A watch keeps observations current. A snapshot reads what the hub already knows |
| Sidebar pins, groups and order | `Sidebar.current` |
| Title, workspace, whether the chat is open and how far it has been read | [Chats.meta](../../crates/protocol/src/client/chats.rs) also works for a closed chat opened from a link |
| Status, agent, composer choice and reasons for waiting | [ChatControls.state](../../crates/protocol/src/client/chat_controls/view.rs) reads the facts needed for Send, Steer and Stop together |
| Queued prompts | [Prompts.queue](../../crates/protocol/src/client/queue.rs) returns pages of previews. [Prompts.read_queued](../../crates/protocol/src/client/prompts.rs) reads one complete prompt at the revision the person chose to edit |
| Background tasks and open follows | [Chats.background](../../crates/protocol/src/client/background.rs) |
| Saved text in the active editor | [ChatDrafts.composer and ChatDrafts.decision](../../crates/protocol/src/client/chat_drafts.rs), which also says whether that approval is still open |
| Questions, proposals, subagents, observations, workspace and chat starts, and replies heard | [Transcripts.related](../../crates/protocol/src/client/related_records/mod.rs), shared by the chat and its subagent readers |
| Visible rows, writing, delivery of sent prompts, open requests and Retry | [Transcripts.follow](../../crates/protocol/src/client/transcripts.rs) and [Delta.waiting](../../crates/protocol/src/client/window.rs) |
| Outline, Find and expanded output | `Transcripts.outline`, `find` and `read_part` |

See [the transcript](../principles/transcript.md) for row boundaries, [the reader](../../crates/hub/src/server/readers/stream.rs) for window changes and [the client](../../crates/client-core/src/client/transcript_reader/source.rs) for subscriptions.

### History and live output

| What | Kind | Kept in | Sent by |
|---|---|---|---|
| Chat events, files and images | Event | `events`, `command_output`, `attachments` and attachment files | `Transcripts.follow` and `Transcripts.read_part` |
| The order of a chat's items, the events that contribute to each and which calls are in a row | Derived in the event's transaction | `transcript_documents`, `transcript_items`, `transcript_calls` and `transcript_sources` | `Transcripts.follow` sends current writing first, then the window each reader chooses with `move_window` |
| Writing, compaction, retry progress and speech | Live output | Hub memory | `Transcripts.follow` |
| What a terminal shows | Live output | The worker, with the newest picture in the hub's memory | A terminal's level |

### Records

| What | Why it's the hub's | Kept in | Sent by |
|---|---|---|---|
| Repositories: name and checkout | Roundhouse added each | `repositories` | The hub's level |
| Active projects' IDs and names | Roundhouse adds projects and people can rename them | `projects` | The hub's level, on project records. Client 7 watches the sorted IDs and names through `Projects.summaries` |
| Which repository a project is, kept as the address a worker read once from its checkout's `origin` | Roundhouse's link | `repositories.url` | The hub's level, in the repository's `origin` |
| Workspaces: name, base, worktree's path, status, provider, instance, setup, ports, title, when made and archived | Roundhouse made each, and decides each | `workspaces` | `Workspaces.list` for labels, membership, provider, setup and lifecycle. `Workspaces.detail` for path, base and ports. The hub manages the instance |
| The branch a workspace started on, and the branch an archived one had checked out | Roundhouse chose the first, and recorded the second as the worktree went | `workspaces.branch` | `Workspaces.list` |
| Which pull request is a workspace's, and the branch it was found on | Roundhouse's decision, from the workspace's branches and what GitHub says. Not decided again while its branches aren't known | `workspaces.pull_request_link` and `pull_request_branch` | `Workspaces.list` for the link |
| A workspace's other worktrees: path, the branch it was made on, the chat and agent that made it, status, when made | Roundhouse, which doesn't make any yet | `child_worktrees` | No client |
| A chat's title and saved choice for the next prompt | The hub keeps the picker choice and its origin | `chats`, including `composer` | `Chats.list` and `Chats.meta` for titles, `ChatControls.state` for the choice |
| A chat's queued prompts and delivery receipts | The hub saves each edit against the prompt's revision. The worker reports delivery | `scheduled_prompts` holds receipts and contents still needed for delivery. The log holds sent prompts | `Prompts.queue` and `Prompts.read_queued` for the queue and `Transcripts.follow` for sent prompts |
| Which device sent a prompt | The hub records the authenticated device when a person submits or edits the text | `scheduled_prompts.device` | Given a prompt number, `list_computers` marks the matching computer if available. The device ID stays on the hub |
| The current agent, model, mode, effort and account placement | The hub applies a submitted choice between turns. The worker identifies the machine's login | `chat_execution` | `ChatControls.state` |
| Who started each workspace and chat: the person, or another chat's agent, with the call it started it by | Recorded as Roundhouse made each. NULL for the person, as for every one from before it was kept | `workspaces.started_by` and `chats.started_by` | `Transcripts.related` for starts made by the calling chat, keyed by tool call. A workspace takes precedence over its first chat. Agent tools can also read the origin |
| A chat's activity and attention | The hub derives activity from control, execution and outstanding work. It stamps unread replies and new blocks when they occur | `scheduled_sessions`, `scheduled_prompts` and the reply, approval, turn start and attention fields in `chats` | `Chats.list` for summaries and `ChatControls.state` and `Chats.meta` for the selected chat |
| Whether the agent opened a conversation and what the current run can do | The agent reports both. Its capabilities expire with the run | `chat_execution.agent_opened` and the run in `scheduled_sessions.execution` | `ChatControls.state` for the current run |
| A chat's subagents | Worked out from its log, in the same transaction as the event | `subagents` | `Transcripts.related` |
| Follows, their conditions, progress and outcomes | An agent asked to follow a chat, pull request or workspace start | `follows` | Open follows in `Chats.background`. The hub keeps notification history |
| What a workspace an agent started makes and sends: its chat's agent, model, effort and mode, and the prompt, until the prompt is queued | Asked for by an agent, through its tools | `workspaces.start` | No client. Only the hub reads it |
| Proposals, each revision, and the answers to them | What agents and people entered through Roundhouse | `proposals` and `proposal_revisions` | `Transcripts.related`. `Proposals.revisions` reads full revisions on demand. Each page uses the same proposal reference, including its record version. |
| Drafts: a chat's composer and its answer to an approval, a comment on a workspace's diff, and the new workspace with its files | What a person typed | `chats.draft`, `chats.decision_draft`, `workspaces.comment_draft`, `new_workspace_draft`, `new_workspace_draft_files` and the files | `ChatDrafts.composer`, `ChatDrafts.decision`, `Workspaces.detail` for the comment and the hub feed for the new workspace draft |
| Comments on a workspace's diff | What a person entered | `diff_comments` | `Workspaces.detail` |
| The sidebar's sections, with their names, icons and order, and which workspaces are in each | People and agents arranged them | `sidebar_sections` and `sidebar_members` | `Sidebar.current` |
| Pinned workspaces | Chosen by a person | `sidebar_pins` | `Sidebar.current` |
| How far each chat is read, and when it and its workspace were last worked in | One person's, kept for them | `chats.read_seq`, and the `user_active_at_ms` of `chats` and `workspaces` | `Chats.list`, `Chats.meta` and `Workspaces.list` |
| In conversation mode, which device has each chat's conversation, and how each reply read out ended | One person's, kept for them | `chats.conversation` and `replies_heard` | `Voice.active` and `Transcripts.related` |
| Hub settings, each agent kind's default account, and whether Automatic puts its chats on accounts | Chosen by a person | `hub_settings` and `account_defaults` | The hub's level, on the settings' record |
| Machine providers, the hub default and each project's settings | Chosen by a person | `machine_providers`, `provider_configuration` and `project_machines` | The hub's level, on provider and project records |
| Which GitHub login a running worker uses across reconnects | Chosen at start or changed with Apply now | `worker_logins` holds the account ID or the choice of machine login | [`github_login_preview`](../../crates/hub/src/hub/github_accounts/github_calls.rs) lists the running workspaces a change would affect |
| The default GitHub account | Chosen in Git settings | `hub_settings` | The hub’s settings |
| A project’s GitHub account | Chosen on the project’s Credentials page, otherwise inherited from the hub | `projects.github_account` | The project record |
| A project’s AWS role and region | Chosen on the project’s Credentials page | `projects.aws_role` | `Projects.summaries`, and workers’ links |
| Agents' accounts: the name a person gave one, its held login, its reserve and when it was last used | Roundhouse's, and what it holds | `accounts`, and the login files | The hub's level |
| GitHub accounts: the GitHub user each is, by its ID, its held login, and the app installation it is | Roundhouse's, and what it holds | `github_accounts`, and the login files | The hub's level |
| GitHub Apps, by their ID, with their keys and what each was made from | Roundhouse made each, through GitHub | `github_apps`, and the key files | The hub's level |
| Sign-ins with GitHub | Roundhouse's, so every client shows the same code | `github_sign_ins` | The hub's level |
| Tool servers: name, URL and how each knows the person, and which servers each project has | A person added each | `tool_servers` and `project_tool_servers`, and the files of their keys and sign-ins | The hub's level |
| Clients the hub admits by their keys: each key and the name it's listed under | A person or the client listed each, a device by pairing | `authorized-clients`, in the hub's data directory, with `authorized-clients.lock`, which is held while it changes | `Pairing.paired` |
| Paired devices: when each paired and was last seen | Roundhouse's, and what it holds | `paired_devices` | `Pairing.paired` |
| A workspace's open terminals | A person opened each. Kept while its shell runs | The hub's memory | `Workspaces.terminals` for the list. Each terminal stream carries its own picture |
| Whether the hub is asking an agent which models it offers, and how that went | The hub's own work, which lasts only as long as the hub | The hub's memory, on the list of models' `ModelList` record | `AgentCatalog.current`, and `AgentCatalog.refresh` |
| The current or last failed update on a hub installed as a service, and the result of its latest feed check | The hub tracks its work until it restarts | The hub's memory, in `UpdateStatus` | `HubUpdates.current` |

### Observations

To add an observation, implement [`Kind`](../../crates/hub/src/hub/observations/kind.rs) and register its table in [`Tables::each`](../../crates/hub/src/hub/observations/tables.rs). See [`WorkspaceBranches`](../../crates/hub/src/hub/observations/workspace_kinds.rs) for an example.

- **Choose the key and lifetime separately.** `Of` keys branches by workspace ID. `goes_with` ties them to the worktree so archiving clears them even though the workspace remains.
- **Set [`UNKEPT`](../../crates/hub/src/hub/observations/keepers.rs)** to date the reading when the watch stops, keep the time of the last read or discard the value. Use `IN_MEMORY_ALONE` for values that expire on hub restart, such as a provider's [base image inventory](../../crates/hub/src/hub/observations/hub_kinds.rs).
- **Version the stored key and value together.** Bump `FORM.version` when either encoding changes. The hub [empties only that kind's table](../../crates/hub/src/hub/observations/tests/restarting.rs) without migrating it.
- **Expose only what clients need.** For the records feed, add [`Observation` and `ObservationKey`](../../crates/protocol/src/model/observation/kinds.rs) variants. The hub publishes provider declarations but keeps the inventory for choosing an image to copy.

| What | Whose | Kept in | Sent by |
|---|---|---|---|
| A workspace's lines added and removed | Git's | The hub's memory and `observed_workspace_lines`, each with when it was read. The hub reads them from the worker as a turn ends in the workspace and as its branches move, and while a client follows the workspace its worker, if it's running, watches the worktree and sends them as they change. Forgotten as the workspace is archived | `Workspaces.list` |
| A workspace's changed files, each with its lines and version | Git's | The same read as the line counts. `observed_workspace_changes` holds the summary, up to [5,000 files](../../crates/protocol/src/model/changes/summary.rs). Archiving clears it | `Workspaces.detail`. The [worker](../../crates/protocol/src/worker/worktree_reads.rs) serves pages of changed files and individual file diffs on request |
| How many files a workspace has uncommitted | Git's, as the workspace's worker counts them for a read of its pull request someone asked for | In the observation of how the workspace's pull request stands, below, as of the read that counted them | With that observation |
| A workspace's branches | Git's, as the workspace's worker watches them | The hub's memory, and `observed_workspace_branches`, current while its worker watches them and as of when it went otherwise, and forgotten as the workspace is archived. Nothing is added to `observed_child_worktree_branches`, which is forgotten with the workspace | `Workspaces.detail` |
| Which build a workspace's worker is, while it's another than the hub's | The hub asks each worker for its build on connection, including after a restart, through [Worker.build](../../crates/protocol/src/worker/connection.rs) | The hub's memory while the worker is connected | `Workspaces.detail` for this worker. `Hub.status` for update eligibility across workers |
| What GitHub says of an issue or a pull request: its summary, checks, stack, when a review last asked for changes and when it last left the merge queue, and its branch's rules for checks | GitHub's | The hub's memory and `facets`, each facet with when it was read, under one version | An issue's or pull request's level, `Workspaces.detail` for the workspace's own pull request, and `ReferencesRead` and `WorkspacePullRequest`. The rules only say which checks are required |
| What GitHub says of an issue or a pull request, as a chip draws it | Worked out from GitHub's | The hub's memory and `observed_referenced`, worked out from `facets` while a client follows it, and gone once `facets` forgets it | An issue's or pull request's level, as an observation |
| How a workspace's pull request stands: the pull request, its summary, and how far its worktree is ahead and behind | Worked out from git's and GitHub's | The hub's memory and `observed_workspace_pull_request`, worked out from the workspace's record, its branches and `facets` as any changes | `Workspaces.list` for number and phase. `Workspaces.detail` for the full summary and local state |
| A workspace's pull request's checks, history and stack, of the head they were read at | GitHub's | The hub's memory and `observed_workspace_pull_request_detail`, worked out as the row above | `Workspaces.detail`, matched to the summary by repository, number and head |
| That GitHub showed the project’s GitHub account no repository where a workspace's pull request would be | GitHub's | The hub's memory and `observed_workspace_repository_unseen`, for a workspace it ever showed none, as of the read that heard it. A read that fails for another reason leaves it | `Workspaces.detail` |
| The pull requests each open wait watches, as last read | GitHub's, worked out from GitHub's part of the cache as each read of them ends | The hub's memory and `observed_wait_read`, as of the read. Forgotten as the wait ends, when its record takes it, and with its chat | `Transcripts.related`, and in each answer to the agent |
| Whether the project’s GitHub account can push to a repository | GitHub's, as the hub checks with the project account’s login as it starts, as a worker reads the repository's address, as the selection or its login changes, and each half hour, or what the hub says without asking, as for one not on GitHub | The hub's memory and `observed_repository_reach`, as of GitHub's answer. Forgotten with the repository | The hub's level, as an observation |
| A GitHub account's username, name and email | GitHub's, as the hub asks with the account's login as it's connected, daily after, and at once when it doesn't know them, or with no login, by the user's number, where that login can't be used, and a day on once GitHub says it has no such user, or, for an app's installation, the app's bot, as its record says | The hub's memory, `observed_github_username` for the username and `observed_github_profile` for the name and email, as of the hub's read. Forgotten with the account | The hub's level, for the username, as an observation. The name and email reach no client, and go to workers as git's author for commits |
| What GitHub calls a GitHub App, its owner and its bot, and the user or organization an installation is on | GitHub's, as it says them as it makes the app, and as the app asks it with its key, as the hub starts, each day after and at once when the hub doesn't know them, its bot asked by the app's slug, and where each installation is as each look lists them, each minute | The hub's memory, `observed_github_app_said`, `observed_github_app_bot` and `observed_installed_on`, as of each read. Forgotten with the app, and with the installation's account. The number of what an installation is on stays on its account's row, `github_accounts.installed_on_id`, as what links it to GitHub's installation | The hub's level, as observations |
| Models and efforts by agent for static lists, by agent, service and account for direct calls, or by agent, provider, login and known CLI version for preflight | Static lists in the build, the model service for a connected ChatGPT plan, or the agent's CLI | Static lists stay in the build; dynamic lists live in the hub's memory and `observed_model_catalog`, as of the last answer, forgotten when their account, local CLI source, provider or CLI version changes | `AgentCatalog.current` |
| Who an agent's account is: its email, plan, model provider and how it's logged in | The provider's, read from the agent's login by a worker after each launch on a login on its machine | The hub's memory and `observed_account_identity`, as of the worker's read. Forgotten with its account | The hub's level, as an observation |
| An account's usage limits | The provider's, said by an agent in a report, which says only some at a time | The hub's memory and `observed_account_limits`, each limit with when it was heard, merged with what's kept as each report comes, and as of the newest. Forgotten with its account | `AccountLimits.heard` |
| How full an agent's context is, and its todos | The agent's, said in a report of the chat's current run | The hub's memory, and `observed_session_context` and `observed_session_todos`, as of the report. Forgotten with its chat | `Transcripts.related` |
| The agent's tool servers, tools and icons | The agent reports its servers. The worker fills in definitions and icons | `observed_session_tool_servers`, cleared when the run ends | `Transcripts.related` |
| A chat's goal | The agent reports progress. The hub locates the reply where the agent reported being blocked | `observed_session_goal` for display and `scheduled_sessions.goal` for scheduling | `Observation::ChatGoal` |
| What the API's cache holds of a conversation | The provider's, said by an agent of each of its requests, and told as a request is made while the agent isn't working, as a turn ends, and as something empties it | The hub's memory, and `observed_session_cache`, as of the request, with whether the context is big enough to tell of. Forgotten with its chat | `Transcripts.related` for the chat. Only useful expiration times and their TTLs go to `Workspaces.list` |
| The release a hub installed as a service offers | The hub reads the update feed at startup and every 10 minutes after | The hub keeps the last successful reading and its archive details in memory | `HubUpdates.current` |
| GitHub's limit on each token | GitHub's | The hub's memory | No client |

### Read on request, and not kept

The hub reads [worktree data](../../crates/protocol/src/worker/worktree_reads.rs), setup logs and terminal contents on request. It checks `gh` and SSH identities on the hub’s machine. Pairing codes stay in memory until they expire.

Client 7 reads or watches the hub's process details and activity through `Hub.status`. The hub samples while watched and sends a whole reading when it changes. A status read or watch adds no requests to its own count.

[`Hub.restart` and `Hub.shutdown`](../../crates/protocol/src/client/hub.rs) differ in whether workers keep running. See [shutdown](../principles/failure.md#graceful-shutdown).

### What the hub keeps for itself, served to no client

| What | Kept in |
|---|---|
| The counters that revisions and run IDs come from | `counters` |
| The hub's ID, which it gives its providers | `hub_identity` |
| The instances it asked a provider for | `instances` |
| Each workspace's tools port, and each chat's token for its tools | `tools_ports` and `tools_tokens` |
| Which login each run is under | `runs_under_logins` |
| Each request that made something, so one sent twice is answered the same | `client_request_id` of `workspaces`, `chats` and `diff_comments`, `events.client_msg_id`, and the ask keys of proposals |
| What a workspace is made from, and where its worker runs, as settled when it was made | `workspaces.repo_source` and `worker_environment` |
| Whether a repository's address is to be read from its checkout | `repositories.url_to_read` |
| The agent's conversation ID | `chat_execution.agent_session_id` |
| The chat's control state, handoff, answers owed to its agent, last reported execution and position in the worker's events | `scheduled_sessions` |
| The workspace's current setup attempt and progress through archive or restore | `workspace_progress` |
| When a chat's draft was typed, so the newest typing wins | `chats.draft_typed_at_ms` |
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
| The AWS credentials a workspace’s tools use, which AWS gives for an hour in exchange for one of those tokens | The worker’s memory. A tool gets them by running the worker’s hidden command |
