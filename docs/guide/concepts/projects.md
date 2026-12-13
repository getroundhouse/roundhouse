# Projects

A project groups the repositories, workspaces and settings for something you work on. For example, you can keep a website and its API together. The sidebar lists the project once, and agents working in either repository can use the project's [MCP servers](../reference/settings.md#mcp-servers).

## Add a project

Click **Add project** at the top of the sidebar. Choose one or more repositories. You can mix folders on this computer with repositories from GitHub.

- **From a folder…** lets you choose an existing git checkout. The folder stays where it is.
- **Search your repositories on GitHub** lists repositories your [GitHub accounts](who-agents-are-on-github.md) can see. Tick the ones you want. They stay at the top while you search.

Type a project name or keep the one shown. Click **Add project** to confirm. Nothing is cloned until you confirm.

If one repository fails, point at its error mark to see why. Correct the problem and click **Try again**. Roundhouse uses any clones it already made. **Cancel** leaves those folders in place. Other devices see the project once all its repositories are ready.

### Where repositories are kept

Roundhouse manages its clones internally unless you use the gear below the list to choose a folder. Each clone gets its own folder inside the one you choose. Roundhouse remembers the choice for the next project. Choose a folder if you want to open the repository outside Roundhouse or keep files such as `.env` there for [new workspaces](../get-started/set-up-your-repository.md).

On [another machine's hub](../guides/connect-another-hub.md), choose repositories from GitHub. The hub manages its clones. To use a folder on that machine, open Roundhouse there.

If any repository has no remote address, every workspace in the project needs access to the hub computer's files. A provider with a separate filesystem needs to be able to clone every repository, even when you choose a different one for your workspace.

## Multi-repo projects

To add another repository later, open **Settings**, choose the project, then **Manage repositories**. You can also change the project's name in Settings. The same repository can belong to several projects.

When you make a [workspace](workspaces.md), choose one of the project's repositories. With just one, Roundhouse uses it automatically. The workspace keeps that choice, even if you add more repositories later. Its branch, [setup script](../get-started/set-up-your-repository.md) and pull request all belong to that repository. The top bar shows the repository beside the branch.

If two repositories have the same name, Roundhouse distinguishes both. For example, `acme/api` and `example/api` get folders named `acme-api` and `example-api`. Roundhouse uses numbers when needed, as in `api-1` and `api-2`. If you add the second repository later, new workspaces use the new folder names. Existing workspaces and checkouts stay where they are.

## Repositories on GitHub

Roundhouse links a repository on github.com to GitHub once one of your GitHub accounts can see it. The link is how it finds the repository's pull requests. See [Take a pull request to merge](../guides/take-a-pull-request-to-merge.md).

You can rename a linked repository on GitHub, or move it to another owner, and do nothing in Roundhouse. The link follows the repository by its GitHub ID.

A repository that isn't linked yet shows no pull requests. See [Troubleshooting](../help/troubleshooting.md#the-pull-requests-bar-says-it-cant-see-the-pull-request) for what to check.

## Other git hosts

A folder's repository can be on another host, such as GitLab. It works as a project on the hub's computer, and agents commit and push with that computer's git login.

For now, many of Roundhouse's features depend on GitHub, and they aren't available when a repository is on another git host.

Roundhouse reads pull requests as the default GitHub account across projects. See [Who agents are on GitHub](who-agents-are-on-github.md).
