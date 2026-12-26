# 1Password's SSH agent

## macOS

**With the local provider's `worker --detach` launch, 1Password showed the prompt immediately and named the executable running the worker.** The desktop app was in the background and the hub was running. Moving the worker to a separate executable changed the name in the prompt. Both layouts authenticated.

### Which name and icon appear

The [local provider](../../crates/providers/src/local/starting.rs) runs `worker --detach`. That [short-lived launcher](../../apps/worker/src/worker_role/dialing.rs) starts the worker in a new session and exits. By the time the worker runs `ssh`, its parent can be `launchd` (PID 1). [macOS privacy checks](macos-permissions.md) still use the desktop app's grants for this launch.

These observations cover macOS 27.3 with 1Password 8.12.50 set to **Every time**. A background desktop app started the hub. The workers were stand-ins signed ad hoc and ran `ssh` directly. The combined layout used the hub executable for both roles, as [Roundhouse Hub.app](../decisions/hub-bundle-on-a-mac.md) does. The split layout put a plain worker executable in the hub's `Contents/Helpers`.

| Worker's parent during SSH | Desktop app | Hub | Prompt | Combined | Split |
|---|---|---|---|---|---|
| PID 1 after the launcher exited | In background | Running | Immediate | Probe Hub | Probe Worker |
| Hub | In background | Running | Waiting in menu bar | Probe Desktop | Probe Desktop |
| Hub | Quit | Running | Immediate | Probe Hub | Probe Hub |
| PID 1 after the hub exited | Quit | Exited | Immediate | Probe Hub | Probe Worker |

**Keep the short-lived launcher in the comparison.** Starting the worker directly from the hub hid both prompts while the desktop app ran in the background. Authentication succeeded after opening and approving the waiting requests. The direct child called `setsid` too. That starts a new session and leaves the parent unchanged. The existing detachment step was enough for immediate prompts in both layouts.

**The executable filename is visible to the person approving the key.** Probe Hub and Probe Worker each showed the hub's gear icon, even though the separate worker had no embedded icon. Probe Desktop showed the desktop app's icon. The [installed app check](../standards/manual-checks.md) expects Roundhouse Worker for an agent's push.

**Registration affects visibility.** On macOS 27.2 with 1Password 8.12.44, a detached program in a bundle prompted immediately with its filename and a blank file icon. Registering it through AppKit showed the bundle's name and icon but left the request in the menu bar. A fresh bundle identifier gave the same deferral. This is why [the hub doesn't register as an app](../decisions/hub-runs-from-its-own-copy.md).

**A launcher above the hub made no difference.** On macOS 27.3.1 with 1Password 8.12.50, launchd started a launcher app that started the hub and exited. With another app in front, the prompt appeared at once and named the worker's executable.

### Missing prompts and cached approvals

In 1Password 8.12.50, see **Settings → Developer → SSH key approval frequency** and [1Password's authorization settings](https://www.1password.dev/ssh/agent/authorization).

| Symptom | What to check |
|---|---|
| SSH waits without a dialog | A dot on the 1Password menu bar icon signals a suppressed request. Choose **SSH request waiting** to bring it forward. An unanswered request timed out after about a minute. |
| SSH succeeds without a prompt | Check **Ask for approval** and **Approval lasts**. A timed approval survives locking 1Password. The next request may ask only for an unlock. Quitting 1Password clears approvals. |
| The prompt says **All Applications** | Even with **Once for each app**, a prompt can offer **Approve for all applications**. Selecting it covers that key for every app in the user account for the approval's lifetime. The label alone doesn't identify the caller or the saved setting. |
| 1Password offers to reduce requests | The notice leaves the settings unchanged. Changing **Ask for approval** clears existing approvals. Changing **Approval lasts** affects new approvals. |

### Checking a launch or update

1. Use a test login and key. Set **Ask for approval** to **Every time** to measure prompt visibility. This removes cached approvals and can still leave background requests in the menu bar.
2. Start the test desktop app in the background with `open -gn`. Keep it and the hub running. Have the worker run `ssh` against a loopback server that accepts only the test key and returns a fixed reply.
3. During the prompt, use `ps -o pid,ppid,comm -p <comma-separated PIDs>` for the desktop app, hub, worker and `ssh`. Confirm that the worker's parent is PID 1 and that the worker started `ssh`.
4. Record the name, icon, whether the prompt opened by itself and whether authentication succeeded. Restore the original setting afterwards.

**Prompt visibility and approval reuse are separate checks.** The comparison measured fresh requests. It leaves cached approvals across signed updates and requests from a system LaunchDaemon unverified. Repeat the visibility check through the installed app's actual agent and git process chain.

To check reuse, select **Once for each app** and approve only the requesting app. Confirm a second request succeeds without a prompt on the same build. Repeat across signed builds within the approval lifetime, keeping 1Password running and the settings unchanged.
