# The command line

The `roundhouse` command looks after the hub: it installs, updates and stops it, and pairs other devices with it. Projects, workspaces and chats are in the app.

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

## The hub

| Command | What it does |
|---|---|
| `roundhouse hub status` | Says which version the hub is, how many workers, running sessions and clients it has, and whether it was started by hand, by a client that needed one, or as a service. For a service, it says which release the hub would update to |
| `roundhouse hub stop` | Stops it, and any agents at work on it, which pick up their conversations at their next prompts |
| `roundhouse hub update` | Updates a hub installed as a service to the release `hub status` says it would update to. It downloads and checks it, places it beside the one it runs, and restarts on it, and agents at work keep going |
| `sudo roundhouse hub install` | On a Mac or Linux, makes this build's hub a service that starts at boot, with nobody logged in, and starts it. The hub runs as whoever ran `sudo`, or as the user `--user <name>` names, which root running it with no `sudo` has to. It asks nothing, so a script can run it. It keeps a copy of the build in `/usr/local/lib/roundhouse` and puts `roundhouse` on the PATH for every user. Run from a newer download, it moves the service to that build. Run again from an older one, such as the command on the PATH once the hub has updated itself, it leaves the hub on its build. A hub the app started for that user is stopped first, as `hub stop` does, and the service's takes over its workspaces and chats. One started by hand has to be stopped first. `--auto-update=false` has the hub wait for you to update it, rather than [updating itself](../guides/keep-a-servers-hub-up-to-date.md) once nobody is using it, and `--auto-update=true` turns that on again. Without either, a new hub updates itself, and one already installed is left as it was |
| `sudo roundhouse hub uninstall` | Removes the service, which stops its hub, and the `roundhouse` it put on the PATH. The hub's data stays in its user's data directory |

`hub status`, `hub stop` and `hub update` need a compatible client. This build connects to hubs that support Client 7. For an incompatible hub, run the `roundhouse` that came with it on the hub's machine. Stop it with that command before using `hub install` to install a newer build by hand.

To stop the hub the app started, use Stop Hub in its item in the menu bar or the system tray, which keeps the app from starting another, or quit the app first, since otherwise it starts a new hub as soon as this one stops. A hub installed as a service is yours to start and stop: the app and the command line never start one in its place. It stays stopped until the machine starts again, until `hub install` runs again, or until you start it: with **Start** in the app, which says it's stopped, Start the hub in its hub switcher's menu, or Start Hub in its item in the menu bar, or from a terminal. On a Mac that's `launchctl kickstart system/dev.getroundhouse.hub`, which needs no `sudo`, and on Linux `sudo systemctl start roundhouse-hub.service`. A command that needs the hub while it's stopped says so, and how to start it.

## Paired devices

| Command | What it does |
|---|---|
| `roundhouse device pair` | Prints a QR code and single-use pairing link for another computer or phone, and waits for it to connect |
| `roundhouse device list` | Lists the devices that paired, with when each paired and was last seen |
| `roundhouse device revoke <device>` | Revokes a paired device by name or ID prefix and closes its connections at once |

**Pair a device with this Mac…** in the app's hub switcher generates a link and QR code the same way. See [Connect to another machine's hub](../guides/connect-another-hub.md).
