# Troubleshooting

What to check when something isn't working.

## An agent doesn't answer

[Check the chat’s diagnostics](../guides/chat-diagnostics.md) to see whether your prompt reached the agent and what happened next.

If Roundhouse couldn’t download an agent, check that the machine running the workspace can reach the [publisher](../concepts/the-hub.md#agent-downloads), then try again. Installing another version in your terminal won’t change the version Roundhouse runs.

If you use a machine login, sign in through the publisher’s CLI. Install it first if you don’t have it in your terminal. For Claude, run:

```sh
claude
```

For a [ChatGPT plan connected to the hub](../guides/connect-codex.md), check the account in **Settings → Agents**. If it’s disconnected, choose **Connect again** and sign in to the same workspace. If you declined plan access, click **Continue with ChatGPT** again and allow it.

For a machine login, run `codex login` for Codex or `agy` for Antigravity on the machine running the workspace. Sign in, then send the prompt again. A chat whose agent stopped short picks up its conversation at its next prompt.

## An agent reached its usage limit

The chat ends on a card saying `Usage limit reached`, and when the limit resets. Choose another model in the composer, then click `Retry`, or wait until it resets. The words under it, which are the CLI's, say where to manage your usage. If the agent had work going in the background, it goes on picking up by itself as each task ends, and each try fails the same way. The card says how many times, and what started each, rather than the chat showing a card for each.

## The model refuses every prompt in one chat

An earlier message or tool result may be causing the refusal. Choose the arrow beside `Retry` and select [Rebuild context and retry](../guides/rebuild-context-and-retry.md). The agent gets a fresh conversation with recent history from the chat. If the service reports an unsupported input item, the card also offers this option directly.

## The pull request's bar only offers Create PR

Roundhouse reads pull requests using [the project’s GitHub account](../concepts/who-agents-are-on-github.md). Check the following.

- The project’s account is connected in **Git** and can see the repository.
- The repository is on github.com.
- The branch is pushed with its upstream set, to a branch of the same name, as `git push -u origin HEAD` does, and as a plain `git push` does in a workspace's agents and terminal. One pushed to an address rather than a remote, one pushed with `git push origin HEAD`, which sets no upstream, and one still tracking the branch it was made from, such as `origin/main`, count as not pushed. `git push -u origin HEAD` in the workspace's terminal sets it.
- The pull request is from the branch it's pushed to. One opened from a branch of the same name somewhere else isn't.

Everything else works without `gh`.

## The pull request's bar says it can't see the pull request

GitHub shows the project’s account no repository where the branch's pull requests are, so Roundhouse can't tell whether there's one. It's the same when no account you've connected can see the repository the project's `origin` names, so Roundhouse hasn't linked the project to it. The workspace's name has a warning's sign after it. Rest the pointer on the name, or on the bar's words, for what GitHub said and what to do:

- **If you signed in with GitHub,** and the repository's organization limits which apps can reach it, it has to approve Roundhouse. **Approve on GitHub** opens Roundhouse's page on GitHub, where you grant the organization access, or ask its owners to.
- **If the account uses a token,** give the token the repository, or use one that has it.
- **Otherwise,** ask the repository's owner to give the account access, or connect an account that can see it in [Settings](../reference/settings.md#git), which **Open Settings** opens.

The bar shows the pull request once Roundhouse reads it again, as it does each time the workspace is shown. For a project it hasn't linked, it links it first, which it tries again as you connect an account.

## An agent can't read or wait on a pull request

The agent's call says why. Roundhouse reads the pull requests agents ask for and wait on from GitHub itself, so check that:

- The repository's `origin` is on github.com, and a connected GitHub account can see the repository, so Roundhouse can link the project to it. Roundhouse doesn't read pull requests on GitHub Enterprise Server or on a `ghe.com` host.
- The account in the project’s **Credentials** settings can see the repository. Check **Git** if the project follows the hub default.

If the project needs a login, Roundhouse keeps waiting. It tries again when the account becomes available.

A call that says the pull requests kept changing as they were read, as while a branch is pushed or the queue merges, works once they settle: ask again.

## An agent can't push

Open the Git page in [Settings](../reference/settings.md#git):

- **If you see Push blocked beside the workspace name**, rest the pointer on it to see the account and GitHub’s reason. Ask the repository owner for access or approval for Roundhouse. For a GitHub App, choose **Install on GitHub** if offered.
- **If the project’s GitHub account can’t push,** renew it or select another account under **Credentials** in the project’s settings. A project following the hub default uses the account in **Git**. A running workspace may still use its previous login.
- **If the workspace uses Local,** check [GitHub access](../concepts/who-agents-are-on-github.md#github-access-on-local) under **Machine providers → Local → Credentials**. Restart the workspace if you changed the login source. If you use the computer’s login, check who’s signed in to `gh` and whose SSH key GitHub accepts on that computer.
- **If you’ve added no account,** connect one in **Git**. Restart workspaces using **Hub default** that started without an account.

See [Who agents are on GitHub](../concepts/who-agents-are-on-github.md).

## A sandbox's base image is missing

A base image is the disk the provider copies when you create or restore a sandbox workspace. If the provider confirms that the active image is gone, Roundhouse builds a fresh image and retries the copy once. It never switches to an older build automatically. Existing workspaces keep their disks.

If the provider can't list its images, check that it's reachable from the hub and try again. A connection failure alone won't trigger a rebuild.

## A workspace's setup failed

A failed setup warns, and doesn't block: the workspace is made and the agent still gets your prompt. The chat shows the script's log.

Fix the script in the repository's `.conductor/settings.toml`. Setup runs again for each new workspace, and when a workspace is restored. [Set up your repository](../get-started/set-up-your-repository.md) says how it works.

## Archiving is refused

If a chat still has work in progress, wait for it to finish or choose **Archive anyway** to stop it. That includes turns waiting for approval, background work and follows.

Archiving refuses when the worktree has uncommitted changes, commits on no branch, or submodules, so work isn't lost by accident. Commit or discard them, or say to go on when it asks. It refuses too when git can't read what's in the worktree, as when its folder was deleted or moved by hand, and says what couldn't be read. Say to go on if there's nothing in it to keep.

On Windows, Roundhouse closes the workspace's terminals before moving the worktree aside. A program outside Roundhouse can still block the move by holding a file open or working in that folder. Roundhouse names any program it finds running from the worktree. Close the program or external terminal using the folder and archive again.

If the project folder moved, [put it back in its original location](../guides/archive-and-restore.md#if-the-project-folder-moved) or back up your files before archiving. **Archive anyway** deletes the remaining files and could lose both commits and edits.

If Git has already forgotten the worktree, Roundhouse can archive its empty folder. If files remain, Roundhouse asks before deleting them.

## The app says it can't reach a hub

The hub is the process that runs your agents, and the app starts it when it needs one. If it can't:

1. Quit the app, from its item in the menu bar on a Mac or the system tray on Windows, and open it again.
2. Look at `hub.log` and `app.log`, in the data directory. [Where data is kept](../reference/where-data-is-kept.md) says where that is.

If it began with an update on a Mac, and trying again changes nothing, macOS may be refusing to run the hub, which the app starts from a copy of `Roundhouse Hub.app` inside it. The app goes on updating itself, so a version that fixes it arrives on its card as any other does. [Report it](#report-a-bug), with what the app and macOS each said.

## An agent can't reach a device on your network

On a Mac, a blocked connection fails with `No route to host`, even though the device is on and the internet works.

1. In System Settings, open **Privacy & Security → Local Network** and turn on **Roundhouse Hub**. [Settings](../reference/settings.md#agents-permissions) says what it's for.
2. If it's missing, ask the agent to connect again. macOS asks on the screen of the Mac the hub runs on.

## An update won't install

The bottom of the sidebar says why, with the detail when you point at it. [Updates](../reference/updates.md#problems) lists what it can say.

On a Mac, an app run from where it was downloaded can't replace itself. Move it to Applications.

## No notifications

- On a Mac, check that Notifications is allowed under Permissions, in [Settings](../reference/settings.md#permissions).
- Check `Notify when an agent needs you`, in [Settings](../reference/settings.md).
- The chat you're looking at never notifies, and nothing is told of that happened while the app was closed.

## Windows warns before running the installer

The Windows preview isn't signed, so Windows asks first.

## A prompt costs more than expected

A prompt sent after a long chat's prompt cache has expired writes the whole conversation again. [Watch context and limits](../guides/watch-context-and-limits.md) says how to see it coming.

## Report a bug

Open an [issue on GitHub](https://github.com/getroundhouse/roundhouse/issues), with the build shown at the bottom of the sidebar, or in About Roundhouse, and what you did.
