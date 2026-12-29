# Install

Roundhouse runs on a Mac with Apple silicon. Windows and Linux have first previews.

## What you need

- **Git.** You can create a repository when you add a project.
- **A login for your agent.** Sign in through its CLI on the machine running the workspace or connect [Claude Code](../reference/settings.md#agents) or [Codex](../guides/connect-codex.md) to the hub. Antigravity uses the machine’s login. By default, Roundhouse [downloads the CLI it runs](../concepts/the-hub.md#agent-downloads).
- **GitHub's CLI, `gh`,** for pull requests, with a GitHub account added in [Settings](../reference/settings.md#git), or logged in. Everything else works without it.

## On a Mac

1. [Download Roundhouse](https://releases.getroundhouse.dev/channels/stable/Roundhouse-macos-arm64-Portable.zip) and unzip it.
2. Move it to Applications, and open it.

It's signed and notarized, and it updates itself on [Stable](../reference/updates.md#choose-a-release-channel). [Updates](../reference/updates.md) says what an update does to running agents, which is nothing.

The first time an agent needs you while you're elsewhere, macOS asks whether Roundhouse may show notifications.

## On Windows

A first preview. Download the installer for [amd64](https://releases.getroundhouse.dev/channels/stable/Roundhouse-win-amd64-Setup.exe) or [ARM64](https://releases.getroundhouse.dev/channels/stable/Roundhouse-win-arm64-Setup.exe) and run it. It installs only for you, and updates itself from then on. On a Windows without Microsoft's Visual C++ runtime, it installs that first, which asks for an administrator.

> [!WARNING]
> The installer isn't signed, so Windows warns before it runs. The only checks that run on Windows are a lint, a hub starting and stopping, and a workspace's agent carrying on as the hub restarts.

What differs from the Mac:

- No sound plays when an agent needs you.
- Nothing keeps the computer awake while agents work.
- You can't dictate in other apps.
- There's no conversation mode, and no reading a reply aloud.
- The app's keys have `Ctrl` where a Mac's have `Cmd`, as [Keys](../reference/keys.md) says.
- The menus open from the first button in the window's top left corner, or `F10`. Settings… and Exit are in File, and About Roundhouse and Check for Updates… in Help.
- A repository's setup and archive scripts run in Git for Windows' `bash`, which its installer puts beside `git`.

## On Linux

A first preview. Download the AppImage for [amd64](https://releases.getroundhouse.dev/channels/stable/Roundhouse-linux-amd64.AppImage) or [ARM64](https://releases.getroundhouse.dev/channels/stable/Roundhouse-linux-arm64.AppImage), make it executable, and open it:

```sh
chmod +x Roundhouse-linux-amd64.AppImage
./Roundhouse-linux-amd64.AppImage
```

It updates itself. It needs glibc 2.35 or newer, as on Ubuntu 22.04 and later, Vulkan, and FUSE.

The app also needs a Secret Service, which GNOME Keyring or KWallet provides on most desktops, running and unlocked. Every hub, including this computer's, knows the app by a key it keeps there. Without one, the app connects to no hub and says why. Start or unlock it, then choose **Try again**. The command line and a hub installed as a service don't need one.

What differs from the Mac:

- The app's keys have `Ctrl` where a Mac's have `Cmd`, as [Keys](../reference/keys.md) says.
- The menus open from the first button in the window's top left corner, or `F10`. Settings… and Quit are in File, and About Roundhouse and Check for Updates… in Help.
- A notification needs a notification service, and no sound plays.
- Nothing keeps the computer awake while agents work.
- Dictation can't mute the sound, pause what's playing, or dictate in other apps.
- There's no conversation mode, and no reading a reply aloud.

For [the browser](../concepts/the-browser.md), a Linux hub needs Chrome's shared libraries, which `deb.deps` in Chrome for Testing's download lists. The hub's user must also be allowed to make a user namespace, which Chrome's sandbox needs. Without either, Chrome doesn't start.

## A hub installed as a service

A Mac or a Linux machine with no app on it, such as a server, can run a hub that starts at boot, with nobody logged in, for the app on your other machines to [connect to](../guides/connect-another-hub.md). On that machine, run:

```sh
curl -fsSL https://getroundhouse.dev/hub/install.sh | sh
```

It downloads the newest hub for the machine, checks that Roundhouse released it, and installs it, which takes an administrator, so `sudo` asks for your password. The machine is a Mac with Apple silicon, or Linux on amd64 or ARM64 with OpenSSL 3, which the check uses, as Ubuntu 22.04 and later have.

The hub runs as you, with your files and credentials for its agents. To run it as someone else, such as an account kept for agents, name them:

```sh
curl -fsSL https://getroundhouse.dev/hub/install.sh | sh -s -- --user agent
```

Installing puts `roundhouse` on the PATH for every user of the machine.

The install asks nothing, so a script can run it with nobody at a terminal, such as one a machine runs while it sets itself up. Run it as root, naming who the hub runs as, as above, or as someone whose `sudo` asks for no password. It ends with a status of 0 once the hub is running.

It says how to pair a device with it once it's running. It looks for a newer release every 10 minutes, and [updates itself](../guides/keep-a-servers-hub-up-to-date.md) once nobody is using the app or a command with it. Agents at work keep going. Meanwhile the app on a device connected to it shows a card, whose `Update hub` [updates it](../reference/updates.md#a-hub-installed-as-a-service) at once. On its machine, run `roundhouse hub update` as the hub's user with the build the hub is running. Rerunning the install command also installs the update, but stops any agents at work. Stop an incompatible hub with its matching CLI before reinstalling. Add `--auto-update=false` to the line for a hub that waits for you to update it. [The command line](../reference/command-line.md#the-hub) says what else `roundhouse hub` does.

To install it without the script, download the hub for a [Mac](https://releases.getroundhouse.dev/channels/stable/Roundhouse-macos-arm64-hub.tar.gz), or for Linux on [amd64](https://releases.getroundhouse.dev/channels/stable/Roundhouse-linux-amd64-hub.tar.gz) or [ARM64](https://releases.getroundhouse.dev/channels/stable/Roundhouse-linux-arm64-hub.tar.gz), unpack it, and run `sudo ./roundhouse hub install` where you unpacked it. On a Mac, the download holds the hub's program as `Roundhouse Hub.app`, beside `roundhouse`, which installs it. It isn't an app to open.

When you open Roundhouse as the service’s user, the app uses that hub and its workspaces and chats. It never starts a second hub.

If the service stops while you work, open the hub switcher. With the sidebar closed, use the amber icon beside the sidebar button.

- **On a Mac**, choose **Start the hub** or use **Start Hub** in the menu bar.
- **On Linux**, choose **Copy start command** and run it in a terminal.

If the service has already stopped when you open Roundhouse, the app shows the start button or command in the middle of the window.

## No account

There's no Roundhouse account to make. The app checks for updates and downloads the dictation model when you turn dictation on. The hub asks GitHub about accounts you add and OpenAI about the models available on a connected ChatGPT plan. See [what leaves your machine](../reference/where-data-is-kept.md#what-leaves-your-machine).

Next: the [quickstart](quickstart.md), from adding a project on.
