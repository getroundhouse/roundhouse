# Local workspaces can use project GitHub accounts

**Status:** Implemented.
**First recorded:** 2026-12-17.

Local uses the hub computer’s Git configuration and GitHub login by default. One choice on the hub lets local workspaces use [each project’s GitHub account](project-github-account.md). People who want agents to push as a bot can keep their own login in terminals outside Roundhouse.

New workers take the choice when they start. A running worker keeps its assignment across reconnects. The project account still determines which pull requests the hub can read.

[Projects’ AWS roles](aws-trusts-the-hub.md) are a separate choice beside this one. A running worker hears of it at once, and what it has already started keeps its login. In a project with a role, AWS’s tools see only that role. A command that names one of the computer’s other profiles fails, rather than use a login nobody chose for the project.

## Chosen over

- **Always use the machine’s login.** A project’s bot could read a pull request while the agent pushed and opened it as the person who wanted to review it.
- **Choose another account on Local.** Projects already choose an account and can follow the hub default. A second choice could disagree with both.
- **Install and manage the GitHub CLI.** The worker can supply Git over HTTPS with its existing credential helper. People who use `gh` can install it themselves.

## What it costs

The worker supplies credentials to the processes it starts. It leaves the computer’s Git files alone. [Custom Git settings](../reference/git.md) and [shell profiles](../reference/github.md) can override the workspace login. Local workspaces share the user’s access to files and tools on the computer.

If the worker cannot set up the project login, the hub refuses to start the workspace with the computer’s login. A worker with no project account can still start with GitHub access blocked.
