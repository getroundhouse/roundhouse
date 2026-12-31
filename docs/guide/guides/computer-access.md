# Computer access

Ask an agent to run commands on several computers from one chat. The workspace stays where it is.

## Allow requests

On each computer you want to use, [connect to the hub](connect-another-hub.md). Open **App settings → Computer access** and turn on the hub under **Allow requests from**. Each hub starts off. Turn it off again to end access for all its chats.

> [!WARNING]
> Enable only hubs you trust. Your computer relies on the hub to check approvals, and anyone connected to it can approve. Commands run as you and can change files outside their starting folder or launch programs. The agent receives the output, which stays in the chat.

## Ask in chat

Ask which computers are available or name one directly. “Here” means the computer you sent the prompt from.

```prompt
Compare Xcode here and on Mac mini with the version in the workspace.
```

You can answer from any device on the same hub. The request says **this computer** or names the remote computer. Compare the agent’s reason with the command below it and check the starting folder.

- **Run once** allows just that command.
- **Allow all in this chat**, or **Allow all in chat** on a phone, permits any command on that computer until you close the chat or expand a command and choose **Revoke**.
- **Deny** stops this request.

## Limitations

- **You can’t enable access remotely.** Turn it on from the computer you want to use.
- **Hosting a hub alone doesn’t grant access.** If the workspace runs there, its commands work without the desktop app. If it runs elsewhere, including in a sandbox, connect the desktop app on the hub’s computer and allow requests there.
- **Commands may not run in your usual shell.** On Mac and Linux, they run in zsh if it’s your login shell and in bash otherwise, with the environment your login shell sets up. Windows uses PowerShell.
- **Files don’t transfer automatically.** A command uses the files on the computer where it runs.
- **Running commands can finish after a disconnect.** You can’t stop them from chat while the computer is offline. Pending requests expire. Reconnecting keeps existing permissions and never repeats a command.
- **Keep Roundhouse open on that computer.** The chat can recover a missed result for up to 15 minutes after the command finishes. If the app quits or discards the result before the chat receives it, the outcome stays unknown.
