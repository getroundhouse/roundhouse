# Repository settings

What Roundhouse reads from a repository: scripts, the files to copy into a new worktree, and the variables it sets. A repository set up for Conductor works unchanged, since its files are read too.

## The settings files

A repository's settings are in `.roundhouse/settings.toml`, committed with its code. Five files are read, and the first to set a value wins:

| File | For |
|---|---|
| `.roundhouse/settings.local.toml`, in the repository | Your own overrides, not committed |
| `.conductor/settings.local.toml`, in the repository | The same, as Conductor names it |
| `.roundhouse/settings.toml`, in the worktree | What the repository commits, on the workspace's branch |
| `.conductor/settings.toml`, in the worktree | The same, as Conductor names it |
| `~/.conductor/settings.toml` | Your defaults for every repository |

A file that doesn't parse is skipped with a warning, so a typo doesn't stop a workspace.

## What a file can set

```toml
file_include_globs = """
.env*
config/local.yml
"""

[scripts]
setup = "npm install"
archive = "docker compose down"
```

| Setting | What it does |
|---|---|
| `scripts.setup` | Runs once a workspace's worktree exists, and again when it's restored |
| `scripts.archive` | Runs as a workspace is archived |
| `file_include_globs` | Which ignored files to copy into a new worktree, a pattern to a line |

Scripts run with `bash`, in the worktree, with the variables below. On Windows that's Git for Windows' `bash`, the one installed with `git`, so a script finds Git's programs, such as `touch` and `sleep`. Without it, a script fails, and its log says why.

Conductor's run scripts, `run_mode` and managed settings aren't read.

## Settings for one kind of provider

A provider is where a hub runs its workspaces. Today that's the hub's machine, and workspaces in sandboxes are on the [roadmap](../roadmap.md). A sandbox starts with almost nothing installed, where your own machine has everything, so one setup script seldom fits both. A `[provider.<kind>]` section, in either of Roundhouse's files, sets what's different for workspaces on one kind of provider:

```toml
[scripts]
setup = "npm install"

[provider.microsandbox.scripts]
setup = "./scripts/install-node.sh && npm install"
```

The section replaces only what it names. Here a workspace on `microsandbox` runs its own setup script, and would take `scripts.archive` and `file_include_globs` from the top of the file. Each file is read this way, and then the first file to set a value wins, as above.

The kind is what the provider calls itself, whatever a hub names it: `local` for the hub's machine. Scripts are also told it in `ROUNDHOUSE_PROVIDER`, so a script can branch on it where a section would be too much. Conductor's files have no sections.

## Files to copy

A new worktree has only what git tracks. Roundhouse copies ignored files into it from the repository, by the first of these that's there:

1. `.worktreeinclude`, at the repository's root.
2. `file_include_globs`, in the settings.
3. `.env*`.

Patterns mean what they do in `.gitignore`, one to a line. A line that starts with `#` is a comment.

## Variables

Set for both scripts, and for every agent in the workspace. Everything else they run with is what your login shell exports once it has read your profile, such as a `GH_TOKEN` in `.zshrc`, over what started the hub: the app, a terminal, or the service a hub is installed as. A variable your profile doesn't set keeps the value it had there, and `PATH` has your profile's entries first. On Windows, it's what started the hub. That includes Claude's login settings, such as an `ANTHROPIC_API_KEY`, for an agent on the machine's own login, as [the hub](../concepts/the-hub.md) says.

The hub reads your profile once, as it starts. After you change `.zshrc`, a workspace's new terminal has the change at once, since its shell reads the profile itself, but its scripts and agents have it only once the hub has restarted and the workspace's worker has started again.

| Variable | What it holds |
|---|---|
| `CONDUCTOR_WORKSPACE_NAME` | The workspace's name, such as `euston` |
| `CONDUCTOR_WORKSPACE_ID` | The workspace's ID |
| `CONDUCTOR_WORKSPACE_PATH` | The worktree's path |
| `CONDUCTOR_ROOT_PATH` | The repository's checkout on the hub's machine, when the workspace was made from one (omitted for cloned workspaces) |
| `CONDUCTOR_DEFAULT_BRANCH` | The branch the workspace was made from, such as `main` |
| `CONDUCTOR_PORT` | The first of the workspace's ten ports |
| `CONDUCTOR_IS_LOCAL` | `1` on the hub's machine, `0` on another machine |
| `ROUNDHOUSE_PROVIDER` | The kind of provider the workspace is on, such as `local` |

## Folders Roundhouse uses in a worktree

| Folder | What's in it |
|---|---|
| `.context/` | Where agents are told to keep what they make for their own use, such as screenshots, in folders named for what they hold |
| `.context/attachments/` | The files prompts carried |

Git is told to ignore what's in them, so nothing there shows as a change, unless your repository keeps its own `.gitignore` in `.context/`. Files your repository tracks in `.context/` still show as changes, though a new one there needs `git add -f`.
