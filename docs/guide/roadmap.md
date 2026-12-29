# Roadmap

What's built, and what's designed and not built. The order things are built in, and how each is going, is on GitHub: [milestones](https://github.com/getroundhouse/roundhouse/milestones) for the order, and [issues](https://github.com/getroundhouse/roundhouse/issues) for each piece of work.

## Where it stands

| | |
|---|---|
| **Mac** | Built, for Apple silicon |
| **Windows** | A first preview, for amd64 and ARM64. Unsigned |
| **Linux** | A first preview, as an AppImage for amd64 and ARM64 |
| **Agents** | Claude, Codex and Antigravity, through their CLIs; Codex and Antigravity are exercised on macOS |
| **The hub** | Runs on your machine. A paired desktop can connect over the internet or [on a shared network](guides/reach-a-nearby-hub.md) |
| **iPhone and iPad** | Built from source with Xcode, and not on the App Store; it pairs with hubs and reaches them over the internet or a shared network, switches between them as the desktop does, [switches workspaces from a chat](guides/switch-workspaces-on-iphone.md), starts workspaces and chats with any agent the hub runs, works in their chats, [sends photos](guides/send-photos-on-iphone.md) and [shows workspace diffs](guides/review-its-changes.md#on-an-iphone-or-ipad). A chat's prompt can be dictated, from the microphone in the composer, with a model that hears it on the phone, which it downloads once dictation is turned on. An iPad shows the phone's screens, at its own size |

[Install](get-started/install.md) says what each preview needs, and how it differs from the Mac.

## In testing

[Your own OAuth clients for project MCP servers](guides/use-an-oauth-client.md) let you reuse a registered client across servers in a project and choose permissions separately for each server. This needs Client 7.

## Designed, and not built

These are part of the design, and the app is built to take them. None is built.

- **Peer-to-peer Wi-Fi** between an iPhone and a Mac without a shared network.
- **More agents,** beyond Claude, Codex and Antigravity.
- **Antigravity logins managed by the hub.** The hub already supports Claude Code and [Codex](guides/connect-codex.md).
- **A hub on your own server, or in the cloud,** with workspaces in VMs or sandboxes rather than on your machine.
- **Computer use,** agents working in the apps on your computer.
- **AWS access with no static credentials,** through an IAM role you choose for a project.
- **All of a project’s repositories in every new workspace.** Each repository gets its own worktree.

## Smaller things that aren't built

- **A workspace from another branch or a pull request,** and linking one to an issue.
- **Automatic updates to workspace and chat titles** as the work changes.
- **A page of what each update changes.**
- **A sound on Windows and Linux,** when an agent needs you.
- **Alt opening the menus on Windows and Linux,** as `F10` does.
- **Selecting all of what an opened call shows,** such as a file's lines, a diff, and output over 16 KB.

## Say what's missing

If something you need isn't here, [open an issue](https://github.com/getroundhouse/roundhouse/issues). What the product does is settled there first.
