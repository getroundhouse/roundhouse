# The command line

The `roundhouse` command talks to the same hub as the app, so a workspace made in one shows in the other.

## Find it

It's inside the app:

```sh
alias roundhouse=/Applications/Roundhouse.app/Contents/MacOS/roundhouse
roundhouse --help
```

On a machine where a hub was [installed as a service](#the-hub), `roundhouse` is on the PATH already, for every user, at `/usr/local/bin/roundhouse`.

The hub starts by itself when a command needs it, unless it's [installed as a service](#the-hub).

A hub installed as a service updates itself, and a command its user types is run by the hub's own build of `roundhouse`, so the command keeps up with it. `roundhouse --version` then says the hub's version. `hub install`, `hub uninstall` and `hub stop` are run by the build you typed.

A command acts on the hub of whoever runs it. Two cases are refused, each with what to type:

- **With `sudo` on a Mac,** a command would act as root on your own hub and leave root's files in its data, so it says to run it without. `hub install` and `hub uninstall` are the two that need `sudo`.
- **On a machine whose hub is installed as a service for another user,** a command starts no hub for you. It says who the hub runs as and how to run the command as them, such as `sudo -u agent -H roundhouse device pair`, or to leave `sudo` out where the hub runs as you. If you already have your own hub running there, such as one the app started for you, the command uses that one.

## A task from a terminal

```sh
roundhouse repo add ~/code/my-project
roundhouse workspace create my-project      # Prints the new workspace's name, such as euston
roundhouse session new euston
roundhouse send euston "Fix the login redirect"
```

`send` follows the chat until the agent stops working. `--no-follow` returns as soon as the prompt is recorded.

The command line says "repository" where the app says "project", and "session" where the app says "chat".

## Naming a session

Wherever a command takes a session, give it one of:

- **A session's ID,** or the start of one.
- **A workspace's name,** for that workspace's newest open session.

## Repositories

| Command | What it does |
|---|---|
| `roundhouse repo add <path>` | Adds a project with one local git repository |
| `roundhouse repo list` | Lists projects and their repositories |

## Workspaces

`ws` is short for `workspace`.

| Command | What it does |
|---|---|
| `roundhouse workspace create <project>` | Makes a worktree on a new branch. With several repositories, pass `--repository <name-or-id>`. `--name` names the workspace, `--base` branches from another ref and `--provider` runs it on a provider other than the project's, such as `local` |
| `roundhouse workspace list` | Lists workspaces. `--all` includes archived ones |
| `roundhouse workspace status <workspace>` | Prints the branch it's on, and the files it has changed |
| `roundhouse workspace diff <workspace>` | Everything its branch changes against its base |
| `roundhouse workspace rename <workspace> <title>` | Changes its title. Its name stays |
| `roundhouse workspace archive <workspace>` | Removes the worktree and keeps the branch and history. `--force` archives even if that stops work in a chat or loses changes |
| `roundhouse workspace restore <workspace>` | Brings back an archived workspace's worktree |

## Sessions

| Command | What it does |
|---|---|
| `roundhouse session new <workspace>` | Starts a session. Nothing runs until its first prompt. Takes `--model`, `--effort` and `--permission-mode` |
| `roundhouse session list <workspace>` | Lists a workspace's sessions |
| `roundhouse session set <session>` | Changes the model, effort or approval mode, on the running agent too |
| `roundhouse session rename <session> <title>` | Changes its title |
| `roundhouse session close <session>` | Stops its agent and hides it. The history stays |
| `roundhouse session reopen <session>` | Brings a closed one back |

`--permission-mode` is `plan`, or `bypassPermissions` for full access, which is what leaving it out gives. `roundhouse agents` lists the models an agent is offered, and the efforts of the one a chat starts on. `session new --agent claude` selects Claude, `--agent codex` selects Codex, and `--agent antigravity` selects Antigravity. Leaving out `--agent` uses the hub’s default.

## Talking to an agent

| Command | What it does |
|---|---|
| `roundhouse send <session> <prompt>` | Sends a prompt, then follows until the agent stops working. `--attach <path>` sends a file with it, and can be given more than once |
| `roundhouse attach <session>` | Follows a session's events. `--from` starts partway, `--until-idle` stops once the agent does, and `--json` prints events as JSON |
| `roundhouse log <session>` | Prints a range of a session's events and exits. Takes `--from`, `--limit` and `--raw` |
| `roundhouse cancel <session>` | Stops the agent's current turn. The session stays usable |
| `roundhouse compact <session>` | Asks the agent to compact now. `--keep` says what to keep |
| `roundhouse approve <session> <approval-id>` | Allows the tool's use the agent is waiting on, once, or approves its plan. `--deny <message>` refuses either, with a message to the agent, and a plan refused goes on being planned. Use `answer` for questions in the composer’s place |
| `roundhouse answer <session> <approval-id> <question> <answer>` | Answers a question in the composer’s place, by its text. Answer chat cards in the app. An answer that's an option's label chooses that option, and where several can be chosen, labels separated by a comma and a space choose each. Anything else is typed as the answer, where the question takes one |

## The hub

| Command | What it does |
|---|---|
| `roundhouse hub status` | Says which version the hub is, how many workers, running sessions and clients it has, and whether it was started by hand, by a client that needed one, or as a service. For a service, it says which release the hub would update to |
| `roundhouse hub stop` | Stops it, and any agents at work on it, which pick up their conversations at their next prompts |
| `roundhouse hub update` | Updates a hub installed as a service to the release `hub status` says it would update to. It downloads and checks it, places it beside the one it runs, and restarts on it, and agents at work keep going |
| `sudo roundhouse hub install` | On a Mac or Linux, makes this build's hub a service that starts at boot, with nobody logged in, and starts it. The hub runs as whoever ran `sudo`, or as the user `--user <name>` names, which root running it with no `sudo` has to. It asks nothing, so a script can run it. It keeps a copy of the build in `/usr/local/lib/roundhouse` and puts `roundhouse` on the PATH for every user. Run from a newer download, it moves the service to that build. Run again from an older one, such as the command on the PATH once the hub has updated itself, it leaves the hub on its build. A hub the app started for that user is stopped first, as `hub stop` does, and the service's takes over its workspaces and chats. One started by hand has to be stopped first. `--auto-update=false` has the hub wait for you to update it, rather than [updating itself](../guides/keep-a-servers-hub-up-to-date.md) once nobody is using it, and `--auto-update=true` turns that on again. Without either, a new hub updates itself, and one already installed is left as it was |
| `sudo roundhouse hub uninstall` | Removes the service, which stops its hub, and the `roundhouse` it put on the PATH. The hub's data stays in its user's data directory |

To stop the hub the app started, use Stop Hub in its item in the menu bar or the system tray, which keeps the app from starting another, or quit the app first, since otherwise it starts a new hub as soon as this one stops. A hub installed as a service is yours to start and stop: the app and the command line never start one in its place. It stays stopped until the machine starts again, until `hub install` runs again, or until you start it: with **Start** in the app, which says it's stopped, Start the hub in its hub switcher's menu, or Start Hub in its item in the menu bar, or from a terminal. On a Mac that's `launchctl kickstart system/dev.getroundhouse.hub`, which needs no `sudo`, and on Linux `sudo systemctl start roundhouse-hub.service`. A command that needs the hub while it's stopped says so, and how to start it.

## Paired devices

| Command | What it does |
|---|---|
| `roundhouse device pair` | Prints a QR code and single-use pairing link for another computer or phone, and waits for it to connect |
| `roundhouse device list` | Lists the devices that paired, with when each paired and was last seen |
| `roundhouse device revoke <device>` | Revokes a paired device by name or ID prefix and closes its connections at once |

**Pair a device with this Mac…** in the app's hub switcher generates a link and QR code the same way. See [Connect to another machine's hub](../guides/connect-another-hub.md).
