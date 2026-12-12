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
| **Image script** | Sets a machine up for the whole project, once, before Roundhouse keeps it as the project's image |
| **Setup script** | Runs in each new workspace, once its branch is checked out, as [Set up your repository](../get-started/set-up-your-repository.md) says |
| **Archive script** | Runs as a workspace is archived, to clean up what setup started |

A provider that runs workspaces on a machine you already use, such as this Mac, has no size and no image, since the machine is yours. Its setup and archive scripts are set here too.

## Every workspace starts from an image

On a provider that makes machines, each new workspace is a copy of its project's image, and none starts from an empty machine. Roundhouse builds the image from the provider's stock system: it installs what it needs to run a workspace, clones the project, and runs your image script. A project with no image script still gets an image, which holds everything but what the script would have added.

On microsandbox the stock system is Ubuntu 24.04, with `git`, `curl` and the agents' command lines installed by the time your script runs.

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
- **When you ask,** with **Rebuild** in the project's settings.
- **When the project's first workspace on a provider is made,** if nothing has built one there yet.
- **When you make a workspace from an image over a day old,** if the default branch has moved since it was built.
- **When you make a workspace from an image over a week old,** whatever has changed, so the agents' command lines in it stay current.

Nothing is built as you add a project, so you can choose its providers and set them up first. Nothing is built for a project while you make no workspaces in it, either.

A new workspace is a copy of the newest image that finished building, and never waits for a newer one that's building. So the workspace that finds an image old still starts from it, and the next one starts from the new image. Until the project's first image has built there's none to copy, so a workspace made by then waits for it, and its chat shows the build's log.

An image that fails to build changes nothing. New workspaces go on starting from the last one that built, and the project's settings show the log of the one that failed. If it's the project's first, no workspace starts there until one builds, and a workspace that was waiting shows the log and says so.

## From the command line

`roundhouse repo machines` shows and sets the same settings for one provider, and takes each script from a file:

```sh
roundhouse repo machines roundhouse --provider studio
roundhouse repo machines roundhouse --provider studio --cpus 16 --memory-gib 10 --image-script image.sh
roundhouse repo machines roundhouse --provider studio --rebuild
```

The first prints the project's settings on that provider, and how its newest image stands. The second saves a size and an image script, which builds a new image. The third builds one as things are.
