# Settings

Settings brings together this app, the selected hub and its projects. For a repository’s own settings, see [Repository settings](repository-settings.md).

`Cmd-,`, the gear at the bottom of the sidebar, or Settings… in the app menu, or in File on Windows and Linux, shows Settings in place of the sidebar and the workspace. Escape or `Cmd-W` goes back to where you were. Escape first closes an open dialog or panel, as **Cancel** does.

When a page fills the window, choose **Back** to see its list of pages. From a project or the app’s pages, choose **All settings** to switch projects or search. **Back** above the search field closes Settings. `Cmd-F` takes you straight to search at any width.

![General, the first page of Settings](../../spec/screens/settings.png)

- **Switches and menus take effect immediately.** To rename a project or provider, edit the name and click **Save** or press Return. Clicking away leaves the saved name alone.
- **Switching hubs keeps Settings open.** Each hub remembers its page until you close Settings. After that, switching hubs shows workspaces again.
- **A search at the top finds a setting** by what it's called or what it does. `Cmd-F` puts the cursor in it.

## Projects

To [archive a project](../guides/archive-a-project.md), open its **General** settings. When you have archived projects, point at the **Projects** heading or use Tab to reach **Archived**. You can view their workspaces, restore a project or delete it permanently.

Choose a [project](../concepts/projects.md) in the sidebar. It opens on **General**, where you can change its name. Open **Credentials** to choose the GitHub account and the [AWS role](../guides/give-agents-access-to-aws.md) its agents use.

Open **Repositories** to see where each repository is kept. Choose **Manage repositories** to add or [remove repositories](../guides/archive-a-project.md#take-one-repository-out). Open **Machines** to choose how new workspaces start. Open [MCP servers](#mcp-servers) to connect tools for this project.

## General

| Setting | What it does | Starts |
|---|---|---|
| Always expand thinking | Shows thinking in full. [Codex highlights](chats/what-a-chat-shows.md#thinking) start on one line | Off |
| Keep running in the menu bar | On a Mac, closing the window or quitting leaves Roundhouse in the menu bar, where its item shows this Mac's hub, and the item's Quit Roundhouse quits. On Windows it's Keep running in the system tray, and does the same there. Off, closing the window and quitting quit. See [The hub](../concepts/the-hub.md) | On, but off in a build run from a checkout |
| Keep computer awake while agents are working | Stops the Mac going to sleep by itself while there's work | On |
| Let agents use a browser | Lets agents open the pages a fetch can't read, and click and type in them, in a Chrome the hub downloads from Google and runs on its computer. See [The browser](#the-browser) | Off |
| [Automatic titles](../guides/keep-titles-up-to-date.md) | Choose **Keep up to date** to let workspace and chat titles follow the work on this hub | First prompt only |

Work is a turn, something an agent left running in the background, or a workspace being set up. An agent that's only waiting on you isn't, since it could wait all night. The display still sleeps, and closing the lid or a low battery still puts the Mac to sleep.

### The browser

**Let agents use a browser** gives the agents of every workspace on the hub a Chrome that runs on the hub's computer. Turn it on only if that's what you want them to reach:

- **An agent can open whatever the hub's computer can,** including its `localhost` and the local network it's on. That holds for a workspace in a sandbox too, which reaches the hub computer's `localhost` this way, though not from its shell.
- **An agent opens only `http` and `https` addresses,** so never a file of the hub's computer, or Chrome's own pages.
- **A page an agent opens reaches less than the agent does.** Chrome stops a page on the internet from fetching from the hub's computer or a private address. A page can still send its tab to one, by a link, a redirect, a form or `window.open`, and can reach one over WebRTC.
- **Turning it on downloads Chrome from Google,** about 200 MB, in the background, so an agent's first page doesn't wait for it. While it's on, the hub looks for a newer Stable build once a day.
- **Turning it off closes the pages every agent has open,** stops Chrome, and asks Google nothing more.

The switch doesn't show for a hub on a computer Chrome for Testing has no build for, such as one on Windows on ARM.

[The browser](../concepts/the-browser.md) says what agents can do with it, and how long what it keeps lasts.

## Voice

| Setting | What it does | Starts |
|---|---|---|
| Dictation | Lets you dictate prompts, written answers and comments on files and diffs, once it has downloaded the model, 0.6 GB on a Mac and 0.7 GB on Windows and Linux, and prepared it. A Mac needs macOS 15 or later. Ask first shows a microphone in the composer that offers to turn dictation on. Under it, Settings says how it stands, or why it can't run here, with Retry, and Delete the model. See [Dictate a prompt](../guides/dictate-a-prompt.md) | Ask first |
| Microphone | Sets which microphone Roundhouse uses for dictation on this computer. You can also change it by right-clicking the microphone in the composer. While the one you chose isn't connected, dictation uses the system's default | System default |
| Dictation language | The language you dictate in. Auto tells which from what you say. Choosing yours hears it better, and never writes it in another alphabet, as Auto can a short phrase said quickly, such as English in Cyrillic | Auto |
| Dictate in other apps | On a Mac, has holding the right Command key in any other app, such as Slack, a browser or Notes, dictate into the field you're typing in, once you let go. It needs Dictation on, and Control other apps and Input Monitoring under [Permissions](#permissions). Under it, Settings says what's still missing. See [Dictate in other apps](../guides/dictate-a-prompt.md#dictate-in-other-apps) | Off |
| Mute sound while dictating | On a Mac or Windows, mutes its sound while you dictate, and unmutes it once you stop. On a Mac, speakers that set their own volume, such as a display's, play on | Off |
| Pause media while dictating | On a Mac or Windows, pauses the music or video your keyboard's play key controls and resumes it after dictation. On a Mac, [playback can wait briefly](../guides/dictate-a-prompt.md#mute-or-pause-whats-playing) for Bluetooth headphones to return to music quality | Off |
| Keep recordings | Keeps what you dictate, and what you say in conversation mode, in your data directory: its audio, what was written, what you then sent, the words it was heard with, and what those were picked from, such as what you'd typed and your changed files' names. Dictation can then be tried again on what you really say. None of it is uploaded. Turning it off keeps what's there, and **Delete recordings** deletes it | Off |
| Speech | On a Mac with macOS 14 or later, reads the agent's replies out in conversation mode, and a finished turn's final message when you press its speaker, once it has downloaded the voice, about 65 MB. Ask first lets conversation mode's card, or the speaker's, offer to turn it on. Under it, Settings says how it stands, with Retry. See [Talk with the agent](../guides/talk-with-the-agent.md) | Ask first |
| Speech speed | How fast the agent's replies are read out. Faster is about 1.2 times as fast as Normal, and Fastest about 1.4 times. A change takes effect from the next reply | Normal |

## Notifications

| Setting | What it does | Starts |
|---|---|---|
| Notify when an agent needs you | Shows a notification as a chat comes to need you | On |
| Play a sound | Plays a sound at the same moments, whether or not a notification shows | On |
| Sound | Which sound: Chime, the app's sound, or one of the computer's alert sounds | Chime |

![The Notifications page](../../spec/screens/settings-notifications.png)

A chat needs you when it has a reply you haven't read, when it's waiting on you for an answer or an approval, or when its agent stopped short.

- **A notification says why:** `Finished`, `Stopped short` or `Waiting on you`, with the workspace and the chat. Clicking it shows the chat.
- **The chat you're looking at never notifies,** unless another app is in front.
- **A notification lasts as long as its chat needs you,** even when Roundhouse restarts in between, such as for an update. Clicking it still shows the chat.
- **The sound plays at most once in two seconds,** so several chats coming to need you together sound once.
- **The app plays the sound itself,** so a Mac's Focus doesn't silence it.
- **Only what happens while the app is open is told of.**

On Windows and Linux no sound plays.

## Computer access

Choose which hubs can ask to run commands on this computer. Each starts off. Turning a hub off stops its running commands and clears its chats’ permissions on this computer. See [Computer access](../guides/computer-access.md).

## Permissions

Only on a Mac. Each system permission the app uses, what it's for, and whether it's allowed, with the button that fixes it. The page never asks by itself: Allow… has your Mac ask, and Open System Settings opens the place there. A row that's off says where to go. What agents can do is under [Agents' permissions](#agents-permissions).

| Permission | What it's for |
|---|---|
| Notifications | Telling you when an agent needs you, with a sound, and the count on the Dock's icon |
| Microphone | Hearing what you dictate |
| Input Monitoring | Dictating on while you hold Space, even if another app comes in front for a moment, and hearing the right Command key held in other apps |
| Control other apps | Putting what you dictate in other apps into the field you're typing in. macOS doesn't ask, so you add Roundhouse yourself |

![The Permissions page](../../spec/screens/settings-permissions.png)

The page checks again every few seconds while it's open, so a row changes soon after you allow it.

## Updates

Click the app version at the bottom of the sidebar to open **App settings → Updates**. A service has a separate **Updates** page under **Hub settings**.

| Setting | What it does | Starts |
|---|---|---|
| Release channel | Choose [Stable or Edge](updates.md#choose-a-release-channel) for the app or for everyone who uses the selected service | Stable |
| Update automatically | Let a [service](../guides/keep-a-servers-hub-up-to-date.md) install updates when nobody is using it. Agents keep working | On |

## Agents

Choose an agent to see its logins. Select a login to see who’s signed in, when access ends and how much of each limit is left, when the agent reports it. Selecting a login leaves the default alone.

![The Claude Code tab in Agents](../../spec/screens/settings-agents.png)

- **Hub logins** are the Claude Code and [Codex](../guides/connect-codex.md) accounts you’ve connected. Open the settings row above the list to choose a **Default account**. For Claude Code, **Automatic** lets the hub [choose for each chat](#put-chats-on-accounts-automatically).
- **Machine logins** show the last login an agent reported on each machine where it ran. Sign in or out on that machine. Antigravity uses its machine login.
- **Local installation** opens the [choice of CLI](../guides/choose-agents-and-machines.md#choose-where-work-runs) for this agent on the hub’s computer.

A new chat uses the hub default for its agent if you’ve set one. Otherwise it uses the machine’s credentials. A chat keeps its account when you change the default until you [move it](../guides/watch-context-and-limits.md#move-a-chat-to-another-account). If nobody was signed in on the machine or the chat used an API key, it takes the default once you add one. Older chats without an account take the default when their agent next starts.

In **Claude Code settings**, **Use models that need usage credits** adds models your plan doesn’t include. Claude Pro runs Fable only on [usage credits](https://support.claude.com/en/articles/15424964-claude-fable-models-on-your-plan). The switch starts off, which leaves Fable out of the model picker and your levels on Pro. When it’s on, Claude Code spends credits on Fable without asking. Roundhouse can read the plan only when you’re signed in to Claude Code on the machine, so Fable still shows for a Pro account connected with a token.

**Skip Claude’s safety checks** lets Claude run commands it flags as potentially destructive in [Full access](../concepts/full-access-and-plan-mode.md). This switch starts off and applies to every Claude Code account on the hub. Plan mode, questions and plan approvals still wait for you.

In **Codex settings**, **Allow Codex apps** lets Codex chats on a machine login use ChatGPT’s hosted apps (`codex_apps`). This switch starts off and takes effect when Codex next starts. In Full access, Codex calls those apps without asking. Chats using a [connected ChatGPT plan](../guides/connect-codex.md) keep hosted apps off.

![A login’s limits, reserve and account actions](../../spec/screens/settings-agents-card.png)

The first account you connect becomes its agent's default. When updating a hub that already has accounts, the most recently connected or renewed usable account is selected once. If all have expired, the most recent stays selected until you renew it or choose another.

To use a different identity for one project, choose an **Account** under **GitHub** in its **Credentials** settings. The choice applies to all its repositories, including when building a base image. Choose **Hub default** to follow the default again.

### Connect an account

On the **Codex** tab, choose **Connect account**, then **Continue with ChatGPT**. Choose the account and workspace in your browser and allow Roundhouse to use the plan. See [Use your ChatGPT plan with Codex](../guides/connect-codex.md).

For Claude Code, follow these steps.

1. On the **Claude Code** tab, click **Connect account**.
2. Copy the command it shows, `claude setup-token`, and run it in your own terminal. It signs you in through Claude's own page, and prints a token that lasts a year.
3. Paste the token, give the account a name, and click **Connect**.

![Connecting an account, with its token pasted](../../spec/screens/settings-agents-connecting.png)

The app hands the token to the hub, which keeps it in its own data, as [Where data is kept](where-data-is-kept.md) says. The app writes it nowhere. Roundhouse never runs the command or sees you sign in.

A chat under the account names it by the name you gave it, where a login found on the machine shows its email: on the card of its limits, beside Send, or on the context's card when there are no limits.

### Create a GitHub App

Click **Connect account**, then **Create an app**. Agents act as the app's bot, as [Who agents are on GitHub](../concepts/who-agents-are-on-github.md#a-github-app) says. The panel takes you through three steps, and **Cancel** puts it away at any of them:

1. **Choose where to make it,** under your account or an organization, by its name as in its address on GitHub, and the app's name, which starts as the username of an account you've added, or that `gh` is logged in as, with `-roundhouse` after it. Click **Make on GitHub**.
2. **Make it on GitHub,** on the page your browser opens, where GitHub says if another app has the name, and you can change it. Once it's made, GitHub sends you back to Roundhouse, which waits for 30 minutes, and gives the hub the code GitHub sends, which the hub makes into the app's key. **Open GitHub again** opens the page again.
3. **Install it,** with **Install on GitHub**: choose the repositories agents should reach, and come back. Roundhouse looks for it as you do, and the hub every minute, or click **Check again**. Once it's installed, the panel says where, and **Done** puts it away.

![Making an app, waiting for GitHub](../../spec/screens/settings-git-app-on-github.png)

If the hub couldn't take the app's key, as when GitHub didn't answer, **Try again** gives it the same code, which GitHub takes for an hour. After that, the app GitHub made has no key here: delete it on GitHub, or choose another name, and **Start again**.

The installation appears in **Git** under its bot’s name. Choose the bot as the hub default or select it in the project’s **Credentials** settings. An app installed nowhere yet has its own row, saying `Not installed`, with **Install on GitHub** in its menu. **Remove app**, in either menu, has the hub forget the app's key and its installation's login, and asks first. It deletes nothing on GitHub, so delete the app there to be rid of it.

### Put chats on accounts automatically

In **Claude Code settings**, choose **Automatic** under **Default account** to spread new chats across the accounts you've added. As each new chat's agent starts, the hub puts it on the account with the most of its week to spare: what's left beyond what you [reserve](#reserve-part-of-an-accounts-week), for each hour until the week starts again, shared among the chats working on it. So an account whose week starts again tomorrow is used before one with more left that lasts days. An account that's used all of a limit, such as its five hours, isn't chosen, and neither is a login found on a machine. The menu says how much of each account's week is left beside it.

A chat stays on the account it's put on until you [move it](../guides/watch-context-and-limits.md#move-a-chat-to-another-account), and its limits' card says `Chosen automatically`. If no account has usage to spare, a new chat doesn't start, and your message isn't sent. A card at the chat's end lists the accounts, with **Start on** for those with usage left, which spends what they reserve. Choose one, then send your message again. With every account out of a limit, the card says which is back first, and when. Choose an account in the same menu to stop choosing automatically.

![Automatic chosen as the Claude Code default](../../spec/screens/settings-agents-automatic.png)

![A new chat that couldn't start, with the accounts it could start on](../../spec/screens/chat-needs-an-account.png)

### Reserve part of an account's week

Open a Claude Code hub login and choose **Reserve usage** to set how much of its week you keep for yourself. Choose none, 10%, 25%, 50% or all of its 7d limit. Choose an amount in the account editor and click **Save**. [Automatic](#put-chats-on-accounts-automatically) puts no new chat on an account that's down to what it reserves, and none at all on one that reserves all of it. What's reserved is split off the start of the week's bar, which turns amber once the account is down to it. It doesn't stop a chat already on the account, and use outside Roundhouse can spend it too, so a chat says when it's [using the reserve](../guides/watch-context-and-limits.md#when-an-account-uses-its-reserve).

![Reserving a quarter of an account's week, in the account editor](../../spec/screens/settings-agents-reserving.png)

### Renew and disconnect

- **Codex** renews access through the hub. Choose **Renew** to sign in again to the same ChatGPT account and workspace. **Disconnect** removes the login and asks ChatGPT to revoke it. A running chat may keep working until its access expires. Choose **Reconnect** to restore it.
- **A Claude login warns a month before it ends,** in amber, and in red once it has. Open the account, choose **Renew**, run `claude setup-token` again for the same account, and paste the new token in the account editor. The account keeps its name, its limits and its chats.
- **Disconnect** for Claude Code has the hub forget the token, and asks first. To restore the account, choose **Reconnect** and paste a token. It doesn't revoke the token, which still works wherever else you've kept it.

![Claude Code settings for all projects on the hub](../../spec/screens/settings-agents-menu.png)

![Renewing a login that ends in nine days](../../spec/screens/settings-agents-renewing.png)

If an account expires or is disconnected, agents in the chats on it cannot start until you renew or reconnect it. If it's your default, new chats can't start either until you do, or choose another default, which the chats already on it don't follow, so [move them](../guides/watch-context-and-limits.md#move-a-chat-to-another-account) to another account. It stays selected and does not fall back to another account or machine credentials.

## Models

Choose which models each level uses, how fast they run and which level new workspaces start on. See [Customize your model choices](../guides/customize-model-levels.md).

## Git

The GitHub accounts Roundhouse reads GitHub as, and agents push and open pull requests as on the machines it sets up. [Who agents are on GitHub](../concepts/who-agents-are-on-github.md) says which to choose.

![Git, with three accounts added](../../spec/screens/settings-git.png)

- **Git** lists the hub’s accounts with the default first. The hub reads pull requests as the account chosen for each project. **Local** uses the hub computer’s login for Git and `gh` by default. You can change it under [Machine providers](#machine-providers).
- **With none added,** Roundhouse can’t read pull requests. Connect an account for managed workspaces and restart any that began without one.
- **Each row** says how the account was connected, `Signed in`, `Token` or `App`, and only what else needs saying, such as when a token ends, or where an app is installed.

The first account you connect becomes the default. To switch, choose another connected account in **Default account** above the list. The picker shows how each account connected. Only projects following the hub default switch accounts. Their running workspaces switch on the next start. To [switch them immediately](../concepts/who-agents-are-on-github.md#changing-a-login), click **Apply now** below the setting.

### Connect an account

Click **Connect account**, then:

- **Sign in:** the hub asks GitHub for a code, which the panel shows. Copy it, click **Open github.com/login/device**, type it there, and approve Roundhouse. The panel says when you're signed in, or why not, with **Sign in again**. The hub renews the login by itself, so there's no end to watch for.
- **Paste a token:** click **Make one on GitHub**, make a token for the repositories agents should reach, paste it, and click **Connect**. The hub asks GitHub whose it is and when it ends.
- **Create an app:** agents act as its bot, as the next section says.
- **Use gh's login** appears first when `gh` on the hub computer is signed in to github.com and no account holds that login. The panel shows who was signed in when you opened it. Click **Use current login** to connect the account active in `gh` at that moment. [Switching accounts later](../concepts/who-agents-are-on-github.md#ghs-login-on-this-mac) can interrupt GitHub access.

![Signing in with GitHub, with the code to type](../../spec/screens/settings-git-signing-in.png)

Whichever way but `gh`'s, the hub keeps the login in its own data, as [Where data is kept](where-data-is-kept.md) says, and the app writes it nowhere. A sign-in that waits shows on Git in every window until it's approved or cancelled, so you can finish one you started before the app quit.

### Renew and disconnect

- **A token says when it ends,** and in red once it has. Choose **Renew** in its row's **…** menu, and paste a new one in the form that opens.
- **A sign-in says `Renewing`** while the hub renews a token that has ended, and `Needs signing in again` once GitHub won't renew it. Choose **Sign in again** in its menu, and approve it as the same GitHub user.
- **Disconnect** asks first. Workspaces using that account lose GitHub access immediately. The hub forgets the login without revoking it on GitHub. To use it again, choose **Connect account**, or **Connect again** for an app installation. If you disconnected the default, choose another so the hub can read pull requests again.

When a login stops working, **Git** says why and how to fix it. You might need to renew a token, sign in again or reinstall an app. Workspaces using that login can’t push until you restore it or switch them to another account. They never fall back to the machine’s own login. [Who agents are on GitHub](../concepts/who-agents-are-on-github.md) explains how to switch running workspaces.

![Git saying Roundhouse can't use its GitHub account, since the default's token ended](../../spec/screens/settings-git-default-ended.png)

## Machine providers

Choose where workspaces run on the selected hub. **Local** runs them on the hub's computer. **Add provider** sets up Microsandbox to run each workspace in its own Linux virtual machine.

Open **Provider settings** to choose the default for new workspaces. The list shows Local first, then the other providers in alphabetical order. The list stays beside the details even when Local is the only provider. In a narrow window, select a provider to open its details and use **Machine providers** to go back. Selecting a provider leaves the default alone.

Choose **Test connection** to check the selected provider. The result appears in place of the connection status. After **Test passed**, the live status returns. Choose **Test failed** to see the error.

From a project’s **Machines** page, **Manage providers on hub** opens the hub list. Inside a provider, **Edit provider on hub** opens its shared settings. Changes there can affect other projects.

Set **Available to** to **All projects** to share it with current and future projects, or choose one project. Only a shared provider can be the hub default. Where the provider supports **Machine sizes**, you can save CPU and memory settings for projects to reuse.

**Remove provider** deletes the connection and its size settings for every project. Projects that used it as their default return to the hub default. You can’t remove Local or the current hub default. Wait for builds to finish first. A workspace, machine or base image that still needs the provider blocks removal. This includes archived workspaces you can restore.

In a project’s **Machines** settings, choose a provider to override the hub default, or choose **Use hub default** to follow it again. Open a provider to change the project’s base image or workspace size where available. A custom size belongs to that project. Changing a size affects new workspaces and leaves the current image in place.

Open [Workspace scripts](../guides/choose-agents-and-machines.md#run-a-script-on-every-provider) under the project to set the setup and archive scripts for all its providers.

- On **Local → General**, [Storage folder](../guides/choose-local-storage.md) sets where Local keeps new workspaces and managed clones for every project on the hub. Existing files stay where they are.
- On **Local → Credentials**, choose the machine login or each project’s for new and restarted local workspaces, separately for [GitHub](../concepts/who-agents-are-on-github.md#github-access-on-local) and [AWS](../guides/give-agents-access-to-aws.md#local).
- On **Local → Agent installations**, choose the managed or system CLI for each agent across all projects on Local.
- Other providers declare whether Roundhouse supplies the project’s GitHub credentials to their workers.

![Providers, with gh and the SSH key on this Mac both ada's](../../spec/screens/settings-providers.png)

## Agents' permissions

Only for a hub on a Mac. **Permissions** under **Hub settings** shows what macOS lets agents do on that Mac. The page never asks by itself. A row that's off says where to go in System Settings and which app to allow.

| Permission | What it's for |
|---|---|
| Run in the background | Letting agents on this Mac keep working when you quit or update Roundhouse. Only for the hub the app starts |
| Full Disk Access | Letting agents open any folder without macOS asking about each one, such as Desktop, Documents and Downloads |
| Screen Recording | Letting agents take screenshots. Start a new chat after you allow it |
| Control other apps | Letting agents click and type in apps. Shown while Computer use is on. macOS doesn't ask, so you add Roundhouse Hub yourself |
| Local Network | Letting agents reach other devices on your network. macOS asks the first time one tries, and doesn't say whether it's allowed |

![A hub's Permissions page, with each permission off](../../spec/screens/settings-hub-permissions.png)

For another Mac, allow them on that Mac's screen, in person or through screen sharing. This page checks again every few seconds too.

## Roundhouse Link

What Roundhouse runs for the selected hub, outside your infrastructure. [Roundhouse Link](../concepts/roundhouse-link.md) says how each works and what Roundhouse keeps.

| Setting | What it does | Starts |
|---|---|---|
| Relays | Help paired devices and workspaces on other machines reach the hub. You can't turn them off here. A hub whose machine sets `ROUNDHOUSE_RELAYS` uses those instead | On |
| Public address | Gives the hub a public HTTPS address, which some features need. Under it, Settings shows the address, or why it isn't working | Off |

## MCP servers

Choose a project under **Projects**, then **MCP servers**. [Add a server](../guides/add-a-project-mcp-server.md) once to give every workspace in that project its tools, wherever the workspace runs. Servers configured separately in an agent’s CLI stay in the CLI.

> [!WARNING]
> Updating the hub removes servers added for every project and their saved keys and sign-ins. Before updating, make sure you have their URLs and can sign in or get a key again. Add each server to the projects that need it. The update keeps servers already added to individual projects.

![MCP servers for one project](../../spec/screens/settings-mcp.png)

- **Each row** shows the server’s name, host and authentication method. **None** means the server needs no credentials. **Key** means the hub sends a key. **Signed in** changes to **Sign in again** if the login stops working. See [Sign in again](#sign-in-again).
- **The hub keeps the connections.** Changing a key or signing in again affects only this project.

### Add a server

1. Click **Add server** and [search the catalog or paste a server URL](../guides/find-an-mcp-server.md). Click a matching service or name your custom server.
2. For a service from the catalog, click **Edit** to change the name, URL or authentication method. Choose **Key** if the server gave you one, or **None** if anyone who can reach the server can use it.
3. With **Key**, paste it, and change the header it's sent in if the server wants another than `Authorization`.
4. Click **Sign in**, or **Add server**.
5. If **OAuth settings** opens, choose a client and review the permissions. Approve access in the browser and return to the app. The server is added then. With **Add server**, the hub asks the server for its tools, for at most 15 seconds, and the server is added once it lists them.

![Adding an MCP server with a key](../../spec/screens/settings-mcp-key.png)

A Claude agent that's running has the server at once, even while it works. Codex and Antigravity have it once their turn ends, since taking it mid-turn would stop the turn. Taking it also stops the commands Codex left running in the background, so a Codex agent with one running has the server once a turn ends with none. To have it now, choose the right arrow beside it on the chat's plug, or choose **Restart agent** in the chat tab's menu, which restarts the agent, as [Chats](chats.md#the-chats-mcp-servers) says.

In `Authorization`, a key on its own is sent as `Bearer` and the key. One that names its scheme, such as `Basic`, is sent as it is, and so is a key in any other header.

The app hands the key to the hub, which keeps it in its own data, as [Where data is kept](where-data-is-kept.md) says. The app writes it nowhere, and forgets it once the server is added, or as you close the dialog or choose another way in **Authentication**. No agent is given the key: its calls go through Roundhouse on its machine, which adds it.

The name is whatever you like, up to 64 characters. Agents call the server by a name made from it, such as `Linear_Northwind` for `Linear (Northwind)`, so two servers in the same project need distinct names for agents. The dialog says so if they do, and which server has it.

Every app connected to the hub shows the URL. If it looks like it has a key in it, the dialog says so, and lets you go on. If the server takes a key in a header, use **Key** instead.

You can use the same name and URL in different projects. For two accounts in one project, add the server twice under different names.

### If the server doesn't list its tools

The server isn't added, and the dialog says why, such as that it refused the key or can't be reached.

![A server that refuses its key, with Add anyway and Try again](../../spec/screens/settings-mcp-key-refused.png)

- **Try again** asks it again, with the same key.
- **Add anyway** adds it as it is, such as when it's down for now, or only an agent's machine can reach it, since the hub asks from its own machine.
- **Cancel** adds nothing, and you can cancel while it's being asked.

While the hub adds it, the dialog's fields are off, so what it adds is what you sent.

Change what's wrong in the dialog, and the button is **Add server** again. [Saving an edit](#edit) of a server's URL, key or header asks it in the same way. A server you sign in to isn't asked, and nor is one when you change only its name.

### Sign in

When you click **Sign in**, the hub asks the server how to sign in. This can take half a minute. Setup stays open while the hub checks. If the check fails, the form explains why.

When the browser opens, follow the service’s instructions there. Your password goes to the service. Roundhouse never sees it. A new server appears as a **Draft** until you approve it.

![Waiting for a sign-in to an MCP server](../../spec/screens/settings-mcp-waiting.png)

- **On Client 7**, Roundhouse selects all the permissions a new MCP server lists and any others it requires. Open **OAuth settings** before signing in to choose fewer. If the server names none, the service chooses its defaults. Roundhouse also asks to stay signed in when the service supports it.
- **Check the approval site.** Hover over **Waiting for approval** or tab to it to see where you’ll sign in. The service can use a different address from the server. Check that you recognize it before granting access.
- **If you closed the page**, click **Waiting for approval** to reopen the same request.
- **You have 15 minutes.** After that, click **Sign-in timed out** to start a new request with the same choices. If your previous account still works, click the warning beside **Signed in**.
- **To change your choices**, open the row’s **…** menu and choose **Back to setup**. This ends the request and restores your entries. **Discard setup** removes the draft. **Discard changes** keeps the saved connection. If you chose **Sign in again** without editing anything, choose **Cancel sign-in**.
- **If the service refuses access**, click the warning in the row to [check what happened](../guides/find-an-mcp-server.md#if-the-service-refuses-access).
- **You can close Settings or switch projects.** Return to the original project’s **MCP servers** page in this window to retry or finish setup. The form only opens when you ask.
- **Each project can have one sign-in open** in this window, whether you started it in Settings or a chat. You can sign in to a different project at the same time. If both services require the same browser callback port, finish the first sign-in and try the second again.
- **The browser sends you back to the app,** which listens only on `127.0.0.1`, for that one sign-in, and stops as it ends. It hands what it's sent to the hub, and keeps none of it once the hub has it.

The hub keeps the sign-in in its own data, and renews it, as [Where data is kept](where-data-is-kept.md) says. No agent is given it: its calls go through Roundhouse on its machine, which adds the token of the moment.

**On Client 7**, you can [use your own OAuth client](../guides/use-an-oauth-client.md) when a service needs a registered app. Open **OAuth settings** to choose the client and permissions for this server. Click **OAuth clients** beside **Add server** to rename a client, replace its secret or remove an unused client. Roundhouse still needs to verify the service and its support for PKCE with S256.

#### Sign-in on Client 6

Roundhouse says who it is by [a document on its site](https://getroundhouse.dev/oauth/client.json). Where a service doesn't take that, the hub registers Roundhouse with the service as you sign in, which can take half a minute more, and uses the same registration each time you sign in to that server again.

Some servers can't be signed in to. One whose service takes only apps it was told of beforehand, or only apps with a secret, can't be, and nor can one whose service won't register Roundhouse, that doesn't keep a sign-in safe with PKCE, or that doesn't say where to sign in. The dialog stays open and says why. Choose **Key** in it if the server gave you one. If it says that the server has no sign-in, anyone who can reach it can use it, so choose **None**, or **Key** if it gave you one. A server over plain HTTP can be signed in to only on the hub's machine or a private network. An agent sends that sign-in over plain HTTP only where the server's name comes to such an address on the agent's own machine, so one on a laptop away from the network is told to give the server an https URL.

### Sign in again

The hub renews a sign-in by itself, until the service no longer lets it, such as once you've taken Roundhouse off your account there. The server's row then says **Sign in again**, and its tools fail in every chat in the project. While the service can't be reached, or has a problem on its side, you stay signed in, and the hub tries again every few minutes. The server's tools fail meanwhile once the token it last gave has ended.

Choose **Sign in again** in the row's **…** menu, or **Sign in** on [a chat's plug](chats.md#the-chats-mcp-servers), and approve it as before. You can reopen the page or cancel the sign-in from either place. The server keeps its name, so agents go on calling it what they did. An agent that was started with the server connects to it once you've signed in and its turn has ended, as [Chats](chats.md#the-chats-mcp-servers) says.

A server can want more than you allowed when you signed in, as when an agent changes an issue and you allowed only reading. That call fails, the agent is told why, and its other calls work as before. The row says **Sign in for more access**. On Client 7, signing in again starts with what the service granted and adds what the server now requires. If the service didn’t report the grant, Roundhouse uses the previous request. On Client 6, Roundhouse also asks for permissions it requested before.

### When a server refuses a call

If the server refuses its key, an agent gets an error in place of its tools, or of what a call was to answer, such as `Linear refused the key Roundhouse sent it (401)`. A Codex chat's plug says it too, as [Chats](chats.md#the-chats-mcp-servers) says. To give the server another key, choose **Edit** in its row's **…** menu. One that can't be reached from an agent's machine says so in the same way, and so does one that has 8 calls under way that it hasn't answered, which is sent no more from that workspace until one of them ends.

### Where an agent's CLI has a server of the same name

Its CLI decides. Claude uses the one you added here instead. Antigravity uses the one in its settings. Codex merges the two: it uses the one here, but leaves it off if the one in its settings is turned off, and starts no chat if that one is a command to run rather than a URL. The name that counts is the one agents call it, so give either another if you want both.

### Edit

Choose **Edit** in the row’s **…** menu. The dialog names the project the changes apply to. Change the settings and click **Save**. Agents that are running have the change by their next start, and the table says when.

![Editing an MCP server with a key](../../spec/screens/settings-mcp-edit-key.png)

| If you change | Your sign-in or key | Agents that are running |
|---|---|---|
| The name | Is kept | Call it by the new name from their next start |
| What's after the `?` in the URL, such as which tools to have | Is kept | Use the new URL at once. Claude lists its tools again once its turn ends, and other agents at their next start |
| The rest of the URL, which is another server | Is asked for again | Use the new URL at once. Claude lists its tools again once its turn ends, and other agents at their next start |
| **Authentication,** or the key | Is forgotten once you've saved another | Use the new one at once |

A running agent that couldn't connect to the server tries again once you've saved anything but its name and its turn has ended. Antigravity does at your next prompt. An agent on no turn connects as you save. To connect sooner, choose **Connect now** on [the chat's plug](chats.md#the-chats-mcp-servers). To update a working server in Claude Code, choose **Reload** below its tools.

- **To keep the key,** leave its field empty. You can change its header and keep the key.
- **If the server doesn't list its tools,** nothing is saved, and **Save anyway** does it all the same, as [adding one](#if-the-server-doesnt-list-its-tools) says.
- **Where it takes a sign-in,** the button is **Sign in,** and nothing changes until you've approved it in your browser.

### Remove

Choose **Remove** in the row’s **…** menu, then **Remove server**. The hub forgets this project’s connection and its sign-in or key. Other projects keep their connections. A Claude agent that's running loses the server at once. Until Codex and Antigravity do, each call fails, and says Roundhouse can't use the server now. It revokes neither: a key still works wherever else you've kept it, and the service may go on listing Roundhouse until you take it off there.

![An MCP server's menu, with Sign in again, Edit and Remove](../../spec/screens/settings-mcp-menu.png)

## Whose setting it is

A setting belongs to whatever carries it out:

- **How the app looks and behaves is the app's setting,** kept on this machine.
- **What the hub does with the app closed is the hub's setting,** such as keeping the computer awake. The hub keeps it, and it can only be changed while the hub is there to ask.
