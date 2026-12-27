# Choose a drive for Local workspaces

Choose where the [Local provider](set-up-a-projects-providers.md) keeps new workspaces and managed clones. One folder on the hub computer serves every project that uses Local.

## Change the folder

Pick a folder you can write to on the hub computer. Roundhouse can create the last folder in the path if its parent already exists. On a Mac, only your account can have access to the `clones/` subfolder. If it already exists, Roundhouse checks its permissions and leaves them unchanged.

1. Switch to the [hub](connect-another-hub.md) where you run the workspaces.
2. Open **Settings → Machine providers → Local → General**. Under **Storage folder**, click **Change…**.
3. Enter the full path to a folder on the hub computer. When you’re on that computer, you can also click **Browse…**. **Use default** fills in the original folder, `~/roundhouse` on a Mac.
4. Click **Save**. The hub checks that it can write to the folder. If the check fails, the previous setting stays in effect.

![Local’s storage folder on an external drive connected to Mac Studio](../../spec/screens/settings-storage.png)

Existing workspaces and managed clones stay where they are. Restoring an archived workspace uses its original location. A new workspace can use the new folder while sharing an existing clone on the old drive.

## What goes on the drive

| Folder | What it holds |
|---|---|
| `workspaces/` | Each workspace’s files, including build output and dependencies written there |
| `clones/` | The Git history and branches of repositories Roundhouse clones for you. Back these up. A branch can hold the only copy of commits you haven’t pushed. |

The [hub’s data](../reference/where-data-is-kept.md), including chats and logins, stays in place. So do repository folders you chose yourself, other providers’ files and caches tools keep in your home folder. Temporary files go where they do for other programs on that computer. To move them, set [`TMPDIR`](../reference/repository-settings.md#variables) in your shell profile.

## If a drive is missing

Reconnect the drive to the hub computer and click **Retry** under **Storage folder**. A workspace may also need a previous drive if its managed clone is there. Roundhouse keeps the folder you chose. You can still read chats and use workspaces on other drives.
