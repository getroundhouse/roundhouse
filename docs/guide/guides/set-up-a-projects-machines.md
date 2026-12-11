---
published: false
---

# Set up a project's machines

Where each workspace gets its own machine, such as a sandbox, a new machine has nothing your project builds with. A project's machine settings say how big its machines are and what's installed on them, so a new workspace starts with its tools in place and a build that's already warm.

## Whose settings these are

They're your hub's, for one project on one provider. They aren't in the repository, since someone else working on the same repository has their own hub, with other providers and other machines.

To share a setup, commit a script and say which one to name, as [What a script is](#what-a-script-is) shows.

## What you set

Open the project's settings, and choose a provider under **Machines**:

| Setting | What it does |
|---|---|
| **Size** | The CPUs and memory each of the project's machines gets |
| **Image script** | Sets a machine up for the whole project, once. Roundhouse keeps that machine as the project's image, and each new workspace starts as a copy of it |
| **Setup script** | Runs in each new workspace, once its branch is checked out, as [Set up your repository](../get-started/set-up-your-repository.md) says |
| **Archive script** | Runs as a workspace is archived, to clean up what setup started |

A provider that runs workspaces on a machine you already use, such as this Mac, has no size and no image, since the machine is yours.

## What a script is

A script is shell, run with `bash` in the project's worktree, as the machine's user, who can use `sudo` without a password. It can be a few lines:

```sh
sudo apt-get install -y build-essential
cargo build
```

Or it can call a script the repository commits, so that everyone who names it gets the same machine:

```sh
tools/sandbox/install.sh && cargo build
```

## What goes in the image script

Put whatever is slow and the same for every workspace in the image script: installing packages and compilers, fetching dependencies, and building. It runs in a worktree of the default branch, and a new workspace takes that worktree over as it checks out its branch. So what the script built is still there, and the workspace's first build only rebuilds what its branch changed.

Leave what one workspace needs to the setup script, such as writing its port to `.env.local`.

Don't put a key or a login in an image. Every workspace of the project starts from a copy of it.

## When an image is built

Roundhouse builds a new image:

- **When you save an image script,** or change the size.
- **Once a day,** if the default branch has moved since the last one.
- **When you ask,** with **Rebuild** in the project's settings.

A new workspace is a copy of the newest image that finished building, and never waits for one that's building. Only a workspace made before the project's first image has finished waits for it, and its chat shows the build's log.

An image that fails to build changes nothing. New workspaces go on starting from the last one that built, and the project's settings show the log of the one that failed.

## A repository with a committed setup script

If the repository commits a `.conductor/settings.toml`, its setup and archive scripts run on every provider where you've set none.
