---
published: false
---

# Computer use

Computer use takes agents out of the terminal and into the apps on your computer. An agent can open an app, see its windows, and click, type and use its controls. An agent that builds an app can run it and try it out, and any agent can use another app its work needs.

## Turn it on

Turn on **Computer use** in [Settings](../reference/settings.md).

> [!NOTE]
> On a Mac, computer use needs **Screen Recording** and **Control other apps**. [Permissions](../reference/settings.md#agents-permissions) under **Hub settings** shows whether each is allowed, and which app to allow.

## Let Roundhouse Hub control other apps

macOS doesn't ask about **Control other apps**, so add **Roundhouse Hub**, the small app inside Roundhouse that starts the hub:

1. In System Settings, open **Privacy & Security → System & App Protection Override**. Before macOS 27.3 it's called **Device Control and Data Access**, or **Accessibility**.
2. Click **+** and choose **Roundhouse Hub** under **Recently Requested**. If it isn't there, choose **Choose App…**, press `Cmd-Shift-G` and paste the path for how your hub runs:
   - Started by the app: `/Applications/Roundhouse.app/Contents/Library/LoginItems/Roundhouse Hub.app`
   - [Installed as a service](../get-started/install.md#a-hub-installed-as-a-service): `/usr/local/lib/roundhouse/Roundhouse Hub.app`
3. Choose **Override System Protections**, and allow what macOS lists.
4. Start a new chat.

If you've switched Roundhouse off under **General → Login Items & Extensions**, add Roundhouse instead.

## Ask an agent to use an app

Say which app, and what to do in it:

```prompt
Build the app, open it, and click through each tab to check that nothing crashes.
---
Opened Tides
Clicked Forecast in Tides
```

The chat shows each step as the agent takes it, and opening a step shows what it was given and what came back, with a picture of the window where the agent took a screenshot. To look at an app yourself, choose **Show** on the last step in it, and its window comes to your screen. An iPhone or iPad has no Show.

## Access controls

The first time an agent wants an app in a chat, the chat asks you:

- **Allow in this chat**, so the chat doesn't ask about that app again.
- **Always allow in this project**, so no chat in the project asks about it.
- **Deny**, and the agent carries on without it.

Each project's settings list the apps it always allows, where you can remove one.

## How it works

- **Agents use it through an MCP server named `computer`,** which Roundhouse gives every agent while computer use is on.
- **It reads apps through the system's accessibility framework,** Accessibility on a Mac and UI Automation on Windows, which lists each window's controls. It also takes pictures of windows, for what the list leaves out.
- **On a Mac, each agent works on a separate screen,** which Roundhouse adds while the agent uses an app. The app's windows open there, so they don't cover yours, and the agent never moves your pointer or takes your keyboard.
- **It sees only the apps you've allowed,** and nothing else on your screen.
- **It uses an app as you would,** by clicking and typing, so say in your prompt where it should stop.
- **Stop stops it,** and the apps it opened stay as it left them.

## Limitations

- **Computer use isn't supported on Linux,** so a workspace in a sandbox, which runs Linux, can't use apps.
- **An agent uses the apps of the computer its workspace runs on,** so someone has to be logged in there, with the permissions above on a Mac. Where it can't use apps, the agent's first try says why.
- **On Windows there's no separate screen.** An agent's apps open on your desktop, and one can come in front of your window, so what you type goes to it.
- **Some apps can be used by only one chat at a time,** such as one that has a single project open at once. A second chat waits until the first is done with it.
