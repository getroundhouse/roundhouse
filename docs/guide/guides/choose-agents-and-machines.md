# Choose accounts and machines for new work

Choose which account an agent uses for new chats, where new workspaces run and what to run in each workspace. You can make different choices for different projects on the same hub.

## Choose an account for an agent

Open **Settings → Agents** and choose an agent. Select a login to see its plan, remaining limits and reset times when the agent reports them. Opening a login leaves your default alone.

- **Hub logins** are accounts you connect to the hub. Choose **Connect account** on the Claude Code or Codex tab. The first account becomes the default for that agent. To change it, open the settings row above the logins and choose **Default account**. Existing chats keep their accounts.
- **Machine logins** are logins an agent reported on the machine where it ran. Sign in or out on that machine. Antigravity uses machine logins. Two machines can report the same email.

Choose **Renew** on the account to replace a token or renew a ChatGPT sign-in. For Codex, sign in to the same account and workspace. Disconnecting removes the login from the hub. Choose another default or reconnect the account before starting new chats on it.

In **Claude Code settings**, choose **Automatic** to let the hub assign each new chat. It weighs usage left after reserves, reset times and active chats. Open an account and choose **Reserve usage** to keep part of the week for existing chats and chats you assign yourself.

**Skip Claude’s safety checks** applies to every Claude Code account on the hub. It starts off. Turning it on lets Claude run commands it flags as potentially destructive in Full access. Plan mode, questions and plan approvals still wait for you.

In **Codex settings**, **Allow Codex apps** starts off. Turning it on lets Codex chats on a machine login use ChatGPT’s hosted apps, including without asking in Full access. Changes take effect on the next Codex start.

If you use an older hub, update it to see **Skip Claude’s safety checks**, **Allow Codex apps** and **Agent installations**. Updating the app on a paired device alone won’t make these controls appear.

## Choose where work runs

Open **Settings → Machine providers → Provider settings** to choose a default available to all projects. Under a project’s **Machines**, choose a different provider or **Use hub default** to follow future changes. This affects new workspaces.

To run one workspace somewhere else, choose the provider beside the project at the top of the new workspace dialog. It appears when the project can use more than one. The dialog keeps your choice for the next workspace until you change it or choose another project. On an iPhone or iPad, tap **Runs on** above the repositories when the hub has more than one provider. An agent can name a provider when it starts a workspace.

To give a project's workspaces on a provider a base image, with its tools installed and its build done, see [Set up a project on a provider](set-up-a-projects-providers.md).

**Configure on hub** opens Local. To choose an agent’s CLI, open **Agent installations** or follow **Local installation** from that agent’s tab. **Managed** uses the version Roundhouse supplies. **System** uses the one on the computer running the local worker, even if you’re connected from another device.

The choice applies to that agent’s next local launch across projects, including account checks, chat titles and model lookups. Running agents keep their versions. If the system copy disappears, install it again or choose **Managed**.

## Run a script on every provider

Open **Workspace scripts** under the project. Setup runs after checkout in the workspace’s repository. Archive runs before the worktree is removed. Leave either field blank to use the corresponding [repository script](../get-started/set-up-your-repository.md).

> [!WARNING]
> Upgrading clears setup and archive commands saved separately for each provider, even when the commands match. Copy any you need before upgrading. Repository scripts, image scripts, builds, sizes and provider choices stay in place.

Expand **Script variables** and choose a provider under **Preview for** to see what both scripts receive. Changing the preview leaves the scripts and default provider alone. Copy a name or value from its row. Use IDs for conditions that should survive a rename.

| Variable | Value |
|---|---|
| `ROUNDHOUSE_PROJECT_NAME` | Project name |
| `ROUNDHOUSE_PROJECT_ID` | Project ID |
| `ROUNDHOUSE_HUB_NAME` | Name of the computer running the hub. If a Mac’s name is unavailable after one second, Roundhouse uses the first part of its hostname. |
| `ROUNDHOUSE_HUB_ID` | ID of the hub’s database |
| `ROUNDHOUSE_PROVIDER_NAME` | Provider display name |
| `ROUNDHOUSE_PROVIDER_TYPE` | Provider type, such as `local` or `microsandbox` |
| `ROUNDHOUSE_PROVIDER_ID` | ID of this provider connection |

For example, run setup everywhere and start a cache only on the connection with the ID `devbox`.

```sh
set -e
./scripts/setup
if [[ $ROUNDHOUSE_PROVIDER_ID == devbox ]]; then
  ./scripts/start-cache
fi
```
