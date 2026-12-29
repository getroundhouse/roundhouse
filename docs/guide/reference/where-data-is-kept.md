# Where data is kept

Each hub keeps its workspaces and chats on its machine. A desktop connected to another hub reads and controls that machine's state. There's no Roundhouse account, and Roundhouse can't see your code or chats. [Roundhouse Link](../concepts/roundhouse-link.md#what-roundhouse-keeps) says what its servers keep.

Saved hubs, each with its name, its key and the relay it was reached by, and the selected hub are in the desktop's `settings.json`. The app's own key, which every hub knows it by, this computer's included, is in its operating system's credential store: the Keychain on a Mac, Credential Manager on Windows, and the Secret Service on Linux. A hub keeps the keys of the clients it admits, with their names, in `authorized-clients` in its data directory, and its database holds only when each device paired and was last seen.

## The hub's data

| Platform | Directory |
|---|---|
| Mac | `~/Library/Application Support/roundhouse` |
| Windows | `%LOCALAPPDATA%\roundhouse-data` |
| Linux | `$XDG_DATA_HOME/roundhouse`, or `~/.local/share/roundhouse` |

In it:

| | |
|---|---|
| `hub.db` | Machine providers, projects, workspaces, chats and their history (including [automatic title checks and saved summaries](../guides/keep-titles-up-to-date.md#find-out-why-a-chat-title-stayed-the-same)), and each workspace's pull request |
| `telemetry/telemetry.duckdb` | [CPU and memory readings](../guides/chat-diagnostics.md) for the hub, workers and agents, with process and run identifiers and times. The hub keeps readings for a day even when it can’t match a run to a chat. It also keeps [phone diagnostics](#on-an-iphone-or-ipad). Minute summaries last up to 30 days. Older readings can go sooner if the store fills up. |
| `backups/` | Copies of the database from before each migration |
| `github-cache.db` | What the hub last read from GitHub, such as each workspace's pull request, the issues and pull requests chats link to, whether the project’s GitHub account can push to each repository, each GitHub account's username and the name and email its commits are by, and what GitHub calls each GitHub App and where it's installed, how many lines each workspace has added and removed, and its branches, as git last said, who each agent's account found on a machine is, its email, plan and login, what's left of each account's limits, the models each ChatGPT plan offers and the models Codex’s CLI offers on each provider, how full each chat's context is, what its prompt cache holds and which MCP servers its running agent has, including their icons and tools, as agents last said, and what each open wait last read of its pull requests, so it has them as it starts. The hub empties each part of it whose form an update changes, and deleting it while the hub isn't running loses only what's said again: a GitHub account's username is asked of GitHub again within a minute, a workspace's branches are said again once its worker next runs, an account's email and plan show again once an agent next launches under its login, its limits once an agent under it next says them, a chat's context ring and its cache's clock once its agent next works, its MCP servers as its agent's next turn starts, and why a wait's last read failed once it's read again |
| `attachments/` | The files prompts carried, or will carry once an agent's start is set up, and the images and videos replies point to, as they were when each reply came |
| `clones/` | Managed clones made before Local had a storage setting. Keep them with the hub, including when their workspaces are archived. |
| `bundles/` | Unpushed commits saved when archiving workspaces whose provider destroys clones on archive, removed once restored |
| `logins/` | A private file for each login you add in [Settings](settings.md#agents). For Claude Code it holds the token you pasted. For Codex it holds the ChatGPT session, including the refresh token. Disconnecting removes the file. The hub keeps the account and its ChatGPT registration in `hub.db` so you can reconnect to the same workspace |
| `github-logins/` | The tokens of the GitHub accounts you've added in [Settings](settings.md#git), and the key of each GitHub App, a file each, which only you can open. For `gh`'s login, only which GitHub user it's for, since the hub reads its token from `gh`. Disconnecting an account, or removing an app, removes its file |
| `tool-servers/` | The keys of the MCP servers you've added to projects in [Settings](settings.md#mcp-servers), and the sign-ins to them, which are the tokens that keep you signed in, where they're renewed, what the service said it allows, what else a server wants to be allowed, and what its service registered Roundhouse as, where it did, a file each, which only you can open. Removing a server removes its file, and so does saving another key or sign-in for it, or none. With [your own OAuth client](../guides/use-an-oauth-client.md), the hub keeps the client secret in a separate private file. Removing the last server keeps that file until you remove the client or delete the project. Each workspace’s worker receives only its project’s keys and short-lived tokens. It keeps them in memory |
| `hub.log` | The hub's log, a line of JSON for each thing it says. Once it's over 10 MB, the hub next starts a new one, and keeps the last as `hub.log.1` |
| `app.log` | The app's log, kept the same way |
| `worker-logs/` | A Local worker writes to `worker-logs/<instance>.log` on the hub’s computer. A Microsandbox worker writes to `/home/roundhouse/.roundhouse/worker.log` inside its virtual machine. Workers send CPU and memory readings to the hub separately. Their log files stay on the machine where they run. |
| `loopback-worker-endpoint.json` | The key the workers on this computer know the hub by, and the port they dial it at, only on `127.0.0.1`, which only you can open. The hub makes it the first time it starts one of them |
| `loopback-worker-address.json` | Where the workers on this computer find the hub, which it writes each time it starts listening for them, so they find it again if it comes back at another port |
| `discovery/` | One private discovery key per enrolled device. The hub removes the key when you revoke that device. The desktop app keeps its copy in the operating system's credential store |
| `worker-endpoint.json` | The key the workers of a provider other than the local one know the hub by, and the port they dial it at, which only you can open. The hub makes it the first time it gives such a worker a ticket |
| `public-address.json` | Once you turn on the hub's [public address](../concepts/roundhouse-link.md#public-address), the keys it comes from, its certificate and the certificate's private key, which only you can open. Turning the address off keeps the file, so you get the same one again |
| `oidc-signing-key.json` | The key that signs the hub's tokens for services such as AWS, which only you can open. The hub makes it the first time its public address is on |
| `instances/` | A directory for each workspace's worker, with the workspace's setup log, which its archive script adds to. A local worker using a project account also keeps the GitHub token and its Git and `gh` settings here while it runs. While an agent or the setup script runs, the directory also holds a record of it, so it can be stopped if the worker is killed, and while a Claude agent runs, the files its CLI reads, such as the one that tells it where Roundhouse's tools are |
| `daemons/` | A copy of the hub's program, `Roundhouse Hub`, for each version that has started a hub, which that version's hub and its workers run from. On a Mac it's a copy of `Roundhouse Hub.app`, which the app holds the program in, and `current` is a link to the copy the app last started. Once the app, or the command line, starts a hub, it removes each copy that nothing runs from anymore and that's more than a day old, except its own version's. A workspace still at work on the version before keeps that version's copy until it [moves to the new one](updates.md#what-an-update-does). On Windows the hub itself runs from `daemons\Roundhouse Hub.exe`, whichever version it is, so Windows Firewall asks once whether a paired phone may reach it, not after every update |
| `service/` | For a hub [installed as a service](../get-started/install.md#a-hub-installed-as-a-service), each build it has run from, beside `current`, a link to the one it's on. The next hub removes the builds nothing runs from. Installing also keeps a copy of the build outside the hub's data, in `/usr/local/lib/roundhouse`, for the `roundhouse` on the PATH, and `roundhouse hub uninstall` removes that copy |
| `browser/` | Once you turn on [Let agents use a browser](settings.md#the-browser), the builds of Chrome the hub downloads from Google. The hub keeps the newest two, and removes older ones after a download, or as Chrome next starts if it was running then. Turning the browser off keeps them. While Chrome runs, its profile, which goes as it stops. Chrome's log, `chrome.log`, is kept the same way as `hub.log` |
| `settings.json` | The app's [settings](settings.md) |
| `window.json` | Where the app's window was left, so it opens there again |
| `preferences.json` | The last workspace and [sidebar arrangement](workspaces.md#the-sidebars-order) for each hub, and whether long lines wrap in files and diffs |
| `updates/` | On Linux, the updates the app has downloaded |
| `dictation/` | The model that hears what you dictate, 0.6 GB on a Mac and 0.7 GB on Windows and Linux, once you turn dictation on, in a folder for the version it is. A new version deletes what the last one downloaded, once it has downloaded its model. Time Machine leaves it out, since it can be downloaded again. Turning dictation off keeps it, and Delete the model, under Dictation in [Settings](settings.md), frees the room |
| `speaking/` | The voice conversation mode speaks with, and a turn's speaker reads aloud with, about 65 MB, downloaded once speech is on, in a folder for the version it is. Time Machine leaves it out, since it can be fetched again |
| `recordings/` | What you dictate, once you turn on Keep recordings in [Settings](settings.md): a folder for each recording, which only you can open, with its audio, about 4 MB a minute, and a file of what was written, the words it was heard with, and what those were picked from: what you'd typed, the question or proposal you were answering, and the names of your files, branches, workspace, repository and pull request. Beside them is what you sent from where you dictated, which what you only typed isn't in. What you dictate in another app says which app, and what went in. There's no limit on how much room they take, and backups copy them. Turning it off keeps them, and **Delete recordings** deletes them |

For [machine logins](settings.md#agents), the hub keeps the last sign-in report from each agent on each machine in `hub.db`. That can include an account ID, email, plan, login method and time. The machine keeps its credentials.

## Agent downloads

Workers share a [cache of managed agent CLIs](../concepts/the-hub.md#agent-downloads) for your user account on each machine. It’s in `~/Library/Caches/roundhouse/agents` on a Mac, `~/.cache/roundhouse/agents` on Linux and `%LOCALAPPDATA%\roundhouse-data\agents` on Windows. When a worker prepares a CLI, it can remove other versions installed at least a day ago. It keeps any version another worker is using.

## On an iPhone or iPad

The app keeps its own files in its Application Support folder, which only it can open:

| | |
|---|---|
| `hubs.json` | Each paired hub's name, public key and relay, and which hub the app shows |
| `preferences.json` | The workspace it was left on in each hub, so it opens there again |
| `settings.json` | What's chosen in its Settings, such as Dictation and its language |
| `app.log` | Startup, connections, problems sending diagnostics and serious faults. If the log exceeds 10 MiB, the next launch keeps it as `app.log.1` and starts a new one |
| `telemetry/` | Diagnostics waiting to reach paired hubs. The app retries across launches for up to a day. It keeps up to 10 MiB of log entries, 5 MiB of measurements and 5 MiB of traces. Older entries go first |
| `recordings/` | Once you turn on [Keep recordings](../guides/dictate-a-prompt.md#dictate-on-an-iphone-or-ipad), dictation audio (about 4 MB a minute), the live and final text, the hint words and their sources, and what you sent from the composer. These stay out of iCloud backups. **Delete recordings** in Settings removes them |
| `dictation/` | Dictation's model, 0.6 GB, downloaded once dictation is on. iCloud's backups leave it out, since it can be downloaded again. **Delete the model**, in Settings, deletes it |

The Keychain holds the phone's identity key and a separate discovery key for each enrolled hub. Forgetting a hub removes its discovery key. The app excludes its private log and pending diagnostics from iCloud backups.

When you forget a hub, the app tries to delete diagnostics waiting for it. If you pair with the same hub again before the app can delete them, it can receive those older diagnostics.

Dictation diagnostics go to the hub you were using when you started recording. Switching hubs leaves that destination unchanged. Each paired hub gets device events such as app startup and how long the model took to load.

The hub keeps detailed measurements for an hour, then one-second summaries for a day and minute summaries for up to 30 days. It keeps routine traces and debug logs for a day. Other logs and slow or failed traces can last a week. Size limits can shorten these times.

## Worktrees

Local keeps new workspaces in `~/roundhouse/workspaces` and managed clones in `~/roundhouse/clones` by default. [Choose a different folder](../guides/choose-local-storage.md) to keep new files on another drive. Existing workspaces and clones keep their paths.

Each workspace is an ordinary Git worktree. Its branch lives in the repository you supplied or the managed clone. Back up managed clones to keep commits you haven’t pushed.

In your repository's git directory, Roundhouse keeps an empty file, `roundhouse-worktrees`, which it locks while it changes the repository's worktrees, so that two workspaces being made at once take turns. Leave it there.

In a worktree, Roundhouse uses `.context/`, which git is told to ignore:

- Agents keep what they make for their own use there, in folders named for what they hold, such as `.context/screenshots/`.
- `.context/attachments/` holds the files prompts carried.

## Choosing other places

A hub started from a terminal also reads these environment variables. Changing them leaves existing files in place.

| Variable | Sets |
|---|---|
| `ROUNDHOUSE_HOME` | The hub's data |
| `ROUNDHOUSE_WORKSPACES` | The default worktree directory. Its parent is Local’s default storage folder. |

## What leaves your machine

- **[Phone diagnostics](#on-an-iphone-or-ipad)** go to paired hubs. They include the device key, recording identifiers, microphone levels, timings and counts of text updates. They leave out audio, dictated words and hint words.

- **Temporary names and a port on the local network** let paired devices [find a nearby hub](../guides/reach-a-nearby-hub.md).

- **The app's check for updates,** and, once you turn [dictation](../guides/dictate-a-prompt.md) on, its download of the model from Hugging Face, and once you turn speech on, to [talk with an agent](../guides/talk-with-the-agent.md) or hear a reply, of the voice. What you dictate or say is heard on your computer, and what the agent says is spoken there, so no sound leaves it. Recordings you chose to keep stay on it too.
- **The hub’s request for models and efforts** goes directly to OpenAI when a Codex chat uses a [connected ChatGPT plan](../guides/connect-codex.md). It includes the plan’s access token and sends no prompt or project files.
- **Agent downloads** from Anthropic for Claude Code, GitHub for Codex and Google for Antigravity. The worker fetches a missing package directly from its publisher.
- **What your agent sends,** to its model provider, through the Claude, Codex or Antigravity CLI under its login. Codex and Antigravity keep their native sign-ins and conversation files in their own data directories.
- **Your prompts' words and their first images, to write a title,** in a separate call through that chat’s CLI and login: Haiku for Claude, Luna at Low effort for Codex, and Gemini 4 Hydrogen at Low effort for Antigravity.
- **For [automatic titles](../guides/keep-titles-up-to-date.md#which-model-sees-the-work)**, a level 1 model can receive the opening prompt, its images and a linked GitHub issue’s headline. When an agent supplies an initial title, Roundhouse skips that call. Otherwise the hub saves the first summary with either setting. Later checks can use the latest summary and excerpts from up to five recent turns, even across agent switches. A workspace check uses generated titles, initial titles supplied by agents, current goals from its own agent and which chats started others.
- **What `git` and `gh` send** to your remotes and to GitHub with [the workspace’s GitHub login](../concepts/who-agents-are-on-github.md). That can be a hub account or the machine’s own login.
- **What agents ask of the MCP servers you've added to projects in [Settings](settings.md#mcp-servers),** with each server's key, or its sign-in's token, from the machine the agent is on, to that server.
- **Requests for a server's icon,** from the machine the agent runs on to the server's own HTTPS address, without the server's credentials.
- **The hub's calls for an MCP server's tools,** to the server, as you add one with a key or with none, or change its URL or its key, with the key if it has one.
- **The hub's connection to a relay, once another provider's machine runs a workspace.** Its worker reaches the hub through the relay, and over a direct path once one forms. The relay passes on what they send without being able to read it, since the connection is encrypted between the hub and the worker. The hub uses the relays Roundhouse runs, at `relay.getroundhouse.dev`, or those that `ROUNDHOUSE_RELAYS` names on the hub's machine, as comma-separated URLs.
- **The hub's [public address](../concepts/roundhouse-link.md#public-address), once you turn it on.** The hub asks `link.getroundhouse.dev` for its DNS records and certificate, once a day, and connects to a relay for the gateway to reach it through.
- **The hub's read of which worker its release published, once another provider's machine runs a workspace.** The first time it starts a machine of a kind, the hub reads that from where Roundhouse publishes its releases, and the machine downloads the worker from there itself. A hub installed as a service checks for updates at startup, every 10 minutes and when you run `roundhouse hub update`. It checks that each provider's machines can get the matching worker. None of those sends anything of yours.
- **The hub’s calls to OpenAI** to verify, renew and revoke [a ChatGPT sign-in](../guides/connect-codex.md). Only the hub keeps the refresh token. A worker receives short-lived access and Codex calls OpenAI directly.
- **The hub's calls to sign in to an MCP server, and to renew that,** to the server and to the service it's signed in to, as you sign in, and then each time a token is about to end or a server refuses one. Your browser opens the service's page, which sends you back to the app, on `127.0.0.1` on the machine you're at. If you supply your own OAuth client, the hub sends its ID to the service and uses its secret, if any, at the service’s token endpoint. Otherwise the service can read who Roundhouse is from [a document on Roundhouse's site](https://getroundhouse.dev/oauth/client.json), which has nothing of yours in it. A service that doesn't take that is sent what's in it, to register Roundhouse, with the address on `127.0.0.1` you're sent back to, and may keep that once you've removed the server.
- **The hub's requests to Google for Chrome, only while [Let agents use a browser](settings.md#the-browser) is on.** The hub reads Google's list of Chrome for Testing's builds as it's turned on, as the hub starts, and once a day, and downloads a newer Stable build when there is one.
- **The requests for the pages agents open in [the browser](../concepts/the-browser.md), with what they type into them,** from the hub's machine to each site.
- **The app's manifest, as you create a GitHub App,** which your browser posts to GitHub, from a page the app serves on your machine, only on `127.0.0.1`, until GitHub sends you back with a code.
- **The hub's calls to GitHub,** once you add a GitHub account: to ask whose a token is and when it ends, to sign in, to renew a sign-in's token, and once a day to ask again who each account you added is, by the name and email its GitHub profile shows, which agents' commits in repositories on GitHub are by. For a GitHub App, it makes the app from GitHub's code, looks for where it's installed, and makes its installation's tokens. While `gh`'s login on the hub's machine is an account you added, the hub runs `gh` there once a minute to read its token, and asks GitHub whose it is when it changes, as it does each time Connect account opens. And each time the hub starts, `gh` asks GitHub, once on each machine, whether it takes that machine's own login, which Git's Found says.

## Going back a version

An older version can't open a database a newer one has migrated. That's what `backups/` is for: the hub saves a copy before each migration, named for the schema version it holds. The repository's [README](../../../README.md#going-back-a-version) says how to go back to one.
