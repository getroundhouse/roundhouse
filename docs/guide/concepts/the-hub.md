# The hub

The app doesn't run your agents. A hub does, in a process outside the app, and the app is one way of looking at it.

```
 Desktop app      Command line
      └──────┬───────┘
             │
            Hub       Owns workspaces, chats and their history
             │
          Workers     One per workspace: git, the worktree, scripts and diffs
             │
          Agents      Claude, Codex or Antigravity CLI
```

The local hub starts by itself when the app, or the command line, needs it. The desktop can also [connect to a hub on another machine](../guides/connect-another-hub.md), such as using a Windows PC to control workspaces on a Mac.

## What that means for you

- **Agents outlive the app.** Quit the app, and agents keep working. Open it again, and each chat is where its agent has got to.
- **The queue sends without you.** A prompt queued for when the agent finishes is the hub's, so it sends with the app closed.
- **Nothing typed is lost.** The hub keeps what's in each composer, files and all, and ordinary answers you were typing to questions. Secret answers stay only in the window until submitted. It's there when the app opens again.
- **Every client shows the same thing.** What's read, what's queued and where each pull request stands are the hub's record, so the app on every device agrees.
- **Agents keep working through an [update](../reference/updates.md).** The app restarts its local hub even if you quit to install the update. Choose **Stop Hub and Quit** to stop the agents and leave the hub off.

## Background activity on a Mac

Check **Settings → App settings → Permissions → Run in the background**. If it’s off, macOS may stop agents on this Mac when you quit or update Roundhouse. Choose **Open System Settings** and turn on Roundhouse under **General → Login Items & Extensions → Background App Activity**. Opening System Settings cancels the quit or restart.

## In the menu bar

On a Mac, Roundhouse keeps running in the menu bar, so you can see the hub with the window closed. Closing the window, `Cmd-Q` or Quit Roundhouse leaves it there, out of the Dock, and its item's Quit Roundhouse quits it for good. **Keep running in the menu bar**, in [Settings](../reference/settings.md#general), turns this off, so closing the window and quitting quit. A build you run from a checkout of Roundhouse's code has it off until you turn it on.

If Roundhouse started this Mac’s hub, **Quit Roundhouse** from the menu bar icon also lets you stop it. Check **Also stop the hub and its agents**, then choose **Stop Hub and Quit**. This closes the hub’s terminals too.

On Windows, Roundhouse keeps running in the system tray instead, with the app's icon, and the setting is **Keep running in the system tray**. Closing the window, `Ctrl-Q` or Quit Roundhouse takes the window off the taskbar. Click the icon, or open Roundhouse again from the Start menu, to bring the window back, and right-click the icon for its menu. Linux has no item yet, so there closing the window and quitting quit.

The item's menu says whether this computer's hub is running, its version, how many agents are at work and how many other clients are connected, with Open Roundhouse, which brings the window back as you left it. What else it offers depends on who manages the hub:

- **The hub the app started:** Stop Hub, which asks first if agents are at work, and Restart Hub, which stops none. Once stopped, the hub stays stopped, and the app starts no other, until you start it again. The workspace you had open stays on screen, with a strip along the top of the window that says the hub is stopped. Click Start there, Start the hub in the hub switcher's menu, or Start Hub in the item. Quit Roundhouse asks whether to leave the hub running or stop it too.
- **A hub [installed as a service](../reference/command-line.md):** Update Hub when it has found a newer release, as the card in the sidebar offers, and Start Hub once someone has stopped it. It also [updates itself](../guides/keep-a-servers-hub-up-to-date.md) once nobody is using it. The app starts no hub in its place. On a Mac you can start the service again from the window or the hub menu.
- **A hub you started yourself:** only its status, saying it was started by hand.

While the window shows a hub on another machine, the menu says how that hub stands too, under this Mac's.

## Workers

Each workspace has a worker, a process that does the work there: git, the worktree, setup scripts and diffs. By default the worker runs a [copy of the agent’s CLI](#agent-downloads) that Roundhouse manages. On Local you can [use the system copy](../guides/choose-agents-and-machines.md#choose-where-work-runs) instead. A Claude or Codex chat uses the account it's on, which is the default chosen in [Settings](../reference/settings.md#agents) when its agent first starts, or the one you've [moved it to](../guides/watch-context-and-limits.md#move-a-chat-to-another-account) since. A chat whose agent first starts before you've added a default uses machine credentials, and goes on using them once you add one, until you move it. If nobody was signed in on that machine, or it uses an API key, which Roundhouse can't tell apart, the chat goes on the default once you add one. Machine credentials include what your profile, or what started the hub, exports for Claude, such as an `ANTHROPIC_API_KEY`, the Bedrock settings, `ANTHROPIC_BASE_URL` or a `CLAUDE_CODE_OAUTH_TOKEN`, so with no account added, agents there use a key your profile exports, and bill it, without asking as `claude` in a terminal does. To have them use your subscription, add it as an account and make it the default. An account the chat is on always wins over those. When you [connect ChatGPT](../guides/connect-codex.md), the hub renews your sign-in and gives the worker short-lived access to that account. Codex sends model requests directly to OpenAI. Antigravity uses its own login on the worker’s machine.

## Agent downloads

The first time a worker needs a managed CLI, it downloads a specific version from the publisher and checks the download before running it. That first start can take longer. Local workspaces share the download. A base image can already have the packages a remote workspace needs.

Roundhouse leaves your terminal commands alone. The agent reads its usual settings, login and conversations on the machine running the workspace. If you use a machine login, you can still sign in through the CLI in your terminal.

A Roundhouse update can bring a different CLI version. A busy workspace keeps its worker and the version it uses until the [worker updates](../reference/updates.md).

## Where it runs

Today the hub runs on your machine, and so do its workers. It's designed to run on a server or in the cloud too, and that isn't built. An app for iPhone and iPad, built from source, can reach it over the internet or [on a shared network](../guides/reach-a-nearby-hub.md). The [roadmap](../roadmap.md) says where each stands.
