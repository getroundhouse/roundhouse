# The command line

Use `roundhouse` to manage the hub and pair other devices with it. Projects, workspaces and chats are in the app.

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
| `roundhouse hub status` | Says which version the hub is, how many workers, running sessions and clients it has, and whether it was started by hand, by a client that needed one, or as a service. For a service, it shows the result of the last update check |
| `roundhouse hub stop` | Stops it, and any agents at work on it, which pick up their conversations at their next prompts |
| `roundhouse hub restart` | Asks a running hub installed as a service to restart. Agents working on the hub's machine keep going. Browser sessions close. Run `roundhouse hub status` to check when it's back |
| `roundhouse hub update` | Asks a hub installed as a service to check for updates now and install the newest release it can use. An update already in progress continues with the same release |
| `sudo roundhouse hub install` | On a Mac or Linux, makes this build's hub a service that starts at boot, with nobody logged in, and starts it. The hub runs as whoever ran `sudo`, or as the user `--user <name>` names, which root running it with no `sudo` has to. It asks nothing, so a script can run it. It keeps a copy of the build in `/usr/local/lib/roundhouse` and puts `roundhouse` on the PATH for every user. On a Mac, that folder also holds the small app that starts the hub, which keeps [its permissions](settings.md#agents-permissions) across updates. Run from a newer download, it moves the service to that build. Run again from an older one, such as the command on the PATH once the hub has updated itself, it leaves the hub on its build. Either way, installing again restarts the hub and stops any agents at work on it, which pick up their conversations at their next prompts. A hub the app started for that user is stopped first, as `hub stop` does, and the service's takes over its workspaces and chats. One started by hand has to be stopped first. `--auto-update=false` has the hub wait for you to update it, rather than [updating itself](../guides/keep-a-servers-hub-up-to-date.md) once nobody is using it, and `--auto-update=true` turns that on again. Without either, a new hub updates itself, and one already installed is left as it was |
| `sudo roundhouse hub uninstall` | Removes the service, which stops its hub, and the `roundhouse` it put on the PATH. The hub's data stays in its user's data directory |

`hub status`, `hub stop`, `hub restart` and `hub update` need a compatible client. This build connects to hubs that support Client 7. For an incompatible hub, run the `roundhouse` that came with it on the hub's machine. Stop it with that command before using `hub install` to install a newer build by hand.

If the hub is [updating how it stores things](updates.md#when-the-app-says-updating-hub), a command waits for it and shows how far it has got once it knows, such as `Updating hub… 43%`. Only a terminal shows that, so a script reads the same output as always.

To stop the hub the app started, use Stop Hub in its item in the menu bar or the system tray, which keeps the app from starting another, or quit the app first, since otherwise it starts a new hub as soon as this one stops. A hub installed as a service is yours to start and stop: the app and the command line never start one in its place. It stays stopped until the machine starts again, until `hub install` runs again, or until you start it: with **Start** in the app, which says it's stopped, Start the hub in its hub switcher's menu, or Start Hub in its item in the menu bar, or from a terminal. On a Mac that's `launchctl kickstart system/dev.getroundhouse.hub`, which needs no `sudo`, and on Linux `sudo systemctl start roundhouse-hub.service`. A command that needs the hub while it's stopped says so, and how to start it.

## Paired devices

| Command | What it does |
|---|---|
| `roundhouse device pair` | Prints a QR code and single-use pairing link for another computer or phone, and waits for it to connect |
| `roundhouse device list` | Lists the devices that paired, with when each paired and was last seen |
| `roundhouse device revoke <device>` | Revokes a paired device by name or ID prefix and closes its connections at once |

**Pair a device with this Mac…** in the app's hub switcher generates a link and QR code the same way. See [Connect to another machine's hub](../guides/connect-another-hub.md).
