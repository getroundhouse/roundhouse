---
published: false
---

# Projects

A project is something you work on with agents, such as an app, a website, a set of scripts, or designs for a 3D printer. It keeps that work together, and apart from your other projects.

## What's in a project

- **Repositories,** one or several, where the project's files are kept in git.
- **Workspaces,** each one task that an agent works on, in its own copy of those files. See [Workspaces, projects and chats](workspaces.md).
- **Settings,** which apply to every workspace in the project, such as [the apps its agents may use](computer-use.md#access-controls).

## Add a project

Click **Add project**, give the project a name, and choose its repositories:

- **From a folder on this computer.** Roundhouse uses the folder where it is. It doesn't have to be a git repository yet: Roundhouse tells you when it isn't, and makes it one.
- **From GitHub,** any repository your [GitHub accounts](who-agents-are-on-github.md) have access to.
- **A new repository.** Choose its owner on GitHub and who can see it, and Roundhouse makes it there when the project is added. Choose **Not on GitHub** to make it on this computer only.

Keep unrelated work in separate projects. A project is how Roundhouse keeps work apart: its workspaces are grouped together, and what you set for a project applies to everything in it.

### Where repositories are kept

A folder you add stays where it is.

Roundhouse manages its clones internally. It keeps its own clone of each repository from GitHub in its [data folder](../reference/where-data-is-kept.md#the-hubs-data), so there's nothing for you to look after. That clone has no files checked out. You see the repository's files in its workspaces, and it has no ignored files, such as `.env`, to give them.

Choose a folder, with the gear under the list, when you want ordinary clones instead, which you can open and work in outside Roundhouse. Each repository gets a folder of its own inside the one you choose. Each workspace is given the ignored files you keep there. See [Set up your repository](../get-started/set-up-your-repository.md). Roundhouse remembers the folder, and offers it the next time you add a project.

A new repository is kept the same way. One that isn't on GitHub has no other copy, so while Roundhouse manages its clones you choose a folder for it.

A repository that isn't on GitHub exists only in its folder, so only workspaces that run directly on that computer can use it. A workspace that runs anywhere else, such as in a sandbox, works on a clone from GitHub, whether or not you added the repository from a folder.

### On another machine's hub

A hub uses folders on its own machine, which your computer can't choose from. So a project added to [another machine's hub](../guides/connect-another-hub.md) takes its repositories from GitHub, and the hub keeps its own clone of each.

## Multi-repo projects

A project with more than one repository is a multi-repo project. Choose several as you add the project, or open a project's settings later and add another.

Add repositories to one project when they're parts of one thing, or when you want to work on them together: an app and its API, a service and the library it's built on, or everything you maintain for one client.

You can add the same repository to more than one project.

### Workspaces in a multi-repo project

When you make a workspace in a multi-repo project, you choose which of its repositories the workspace works in:

- **One repository** gives a workspace like any other, with that repository's files, a branch and a pull request.
- **Several repositories** gives the workspace a folder for each, side by side, so one agent can change them together. Each is on a branch of the same name, and each that's changed ends as its own pull request.

A workspace keeps the repositories it was made with. Work that turns out to need another one is a new workspace.

Each repository's [setup script](../get-started/set-up-your-repository.md) runs in its own folder.

## Repositories on GitHub

Roundhouse links a repository on github.com to GitHub once one of your GitHub accounts can see it. The link is how it finds the repository's pull requests. See [Take a pull request to merge](../guides/take-a-pull-request-to-merge.md).

You can rename a linked repository on GitHub, or move it to another owner, and do nothing in Roundhouse. The link follows the repository, not its name.

A repository that isn't linked yet shows no pull requests. See [Troubleshooting](../help/troubleshooting.md#the-pull-requests-bar-says-it-cant-see-the-pull-request) for what to check.

## Other git hosts

A folder's repository can be on another host, such as GitLab. It works as a project on the hub's computer, and agents commit and push with that computer's git login.

Pull requests need GitHub, so its workspaces have none.

## Limitations

- **A workspace of several repositories doesn't load what each one keeps for an agent's own CLI,** such as Claude's `.claude/settings.json` and `.mcp.json`. Its agents start in the folder above the repositories, where those files aren't read. Roundhouse tells each agent which folders are there, and to read each one's instructions.
- **Every project uses the same GitHub account.** Roundhouse reads pull requests as the default account, whichever project a repository is in. See [Who agents are on GitHub](who-agents-are-on-github.md).
