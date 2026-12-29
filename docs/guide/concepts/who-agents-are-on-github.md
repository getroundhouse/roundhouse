# Who agents are on GitHub

Choose a default GitHub account for the hub in **Settings → Git**. Projects follow that default unless you choose another account. In Settings, open a project’s **Credentials** page and choose an **Account** under **GitHub**. Choose **Hub default** to follow the hub again.

The account applies to every repository in the project. Roundhouse uses it to read pull requests, check push access and answer agents’ GitHub requests through Roundhouse tools. On machines where Roundhouse supplies credentials, it also uses that account to build base images and start workspaces.

**Local** uses the hub computer’s login by default. You can [choose project accounts for Local](#github-access-on-local) across the hub. Other [machine providers](../reference/settings.md#machine-providers) determine whether their workspaces use project accounts or the machine’s credentials.

## An account you add

In **Settings → Git**, choose **Connect account**. Sign in with GitHub or paste a token. Choose the connected account in the project’s **Credentials** settings. Agents using your account open pull requests as you, so GitHub won’t let you approve them. Their requests count against your rate limit.

Signing in shows a code to enter on GitHub. An organization that limits access to its repositories may need to approve Roundhouse first. Use **Approve on GitHub** in the workspace’s pull request warning. The hub renews your sign-in while it can. If GitHub stops renewing it, sign in again.

Use a fine-grained token to limit access to selected repositories of one owner or when an organization allows tokens but hasn’t approved Roundhouse. When the token expires, renew it from the account’s **…** menu.

The hub [stores the login](../reference/where-data-is-kept.md) and supplies it to managed workers. The desktop app doesn’t store the token.

## `gh`'s login on this Mac

Open **Connect account** and look under **Use gh's login**. The username shows who was signed in to github.com through `gh` on the hub computer when you opened the panel. If you switch accounts before clicking **Use current login**, Roundhouse connects the new account.

![Connecting a GitHub account with gh’s login on this Mac](../../spec/screens/settings-git-choosing-gh.png)

The hub reads the token from `gh` once a minute and keeps it only in memory. Once connected, the account stays tied to that GitHub user. Signing out of `gh` or switching accounts can interrupt pushes within a minute. Sign back in as the same user or choose another account. The GitHub CLI renews its own login.

To change files in `.github/workflows`, you may need to run `gh auth refresh -s workflow` on the hub computer.

## A GitHub App

[Create a GitHub App](../reference/settings.md#create-a-github-app) to have agents commit, push and open pull requests as a bot. You can review and approve its pull requests. The app gets its own rate limit.

The app is private to the user or organization that owns it. Only an organization’s owners and app managers can make one for that organization. Install it on the repositories agents need. Its permissions cover pushes, pull requests, issues, comments, workflows, runs and checks.

Only the hub holds the app’s key. It uses the key to issue a token for each installation and renews it every hour. Each installation appears in **Git**. Select it as the hub default or choose it for an individual project.

![Git, with an app's installation as the default](../../spec/screens/settings-git-app.png)

Removing the app, from its row's `…` menu, has the hub forget its key, and deletes nothing on GitHub. Delete it there, in the developer settings of your account or the organization, to be rid of it.

## GitHub access on Local

In **Settings → Machine providers → Local → Credentials**, choose which login **GitHub** uses. The menu names the account behind each choice.

- **Machine login** uses the Git settings on the hub computer. Roundhouse shows who’s signed in to `gh` and whose SSH key GitHub accepts if they differ.
- **Project accounts** gives each local workspace its project’s account for Git and for `gh` if installed. Git works without `gh`. Change the hub default in **Git**, or choose an account in a project’s **Credentials** settings.

![Local using the hub’s bot by default and a different account for signal-box](../../spec/screens/settings-local-project-accounts.png)

The choice applies across projects on this hub when local workspaces start or restart. It leaves your own terminal and the accounts the hub uses to read pull requests alone.

With **Project accounts**, Git uses HTTPS for standard github.com addresses, including SSH remotes. Custom URL rewrites, SSH aliases and credentials in `.netrc` can bypass it. A shell that exports `GH_TOKEN` or `GITHUB_TOKEN` can override the login for `gh`.

## With no account

Without an account for the project, the hub can’t read its pull requests or wait on them. Workspaces that need credentials from Roundhouse can’t push to GitHub or use `gh`. Machines using their existing credentials are unaffected.

For repositories outside github.com, such as GitLab or GitHub Enterprise, agents use the machine’s login and Git configuration. Machines running Git older than 2.36 also use the repository or machine configuration for the commit author on GitHub.

## When the worker can’t set up GitHub access

Every machine using project accounts needs Git 2.31 or later. If the worker can’t apply the project’s login or block GitHub access, Roundhouse stops using that worker. This can interrupt running agents or a base image build. Check the Git version and whether the worker can write its settings before trying again.

## When the default can't be used

If a token expires, a sign-in fails or an installation is removed, the affected workspaces lose access. They won’t switch to a different identity automatically. Open **Git** to check the account and renew it or sign in again.

If you disconnect the default, projects following it lose access until you select a new default. Projects with an explicit choice keep it. If that account is unavailable, renew it or choose another account for the project.

A signed-in account's token lasts 8 hours, and the hub renews it before it ends, so this happens only if the hub couldn't reach GitHub in time. Git says it's `Renewing` until the hub has. An app's installation's token lasts an hour, and the hub makes the next token well before it ends. So the same goes for it: while GitHub doesn't make a new token, a default installation says `Renewing` once the old one has ended.

## When the project account can't push to a repository

The hub checks whether the project’s account can push to each linked GitHub repository. It checks at startup, when the account or its login changes, and every half hour. A fine-grained token, an app installation or an organization policy can limit access.

If GitHub refuses, **Push blocked** appears beside the workspace name. Rest the pointer on either one or press Tab to reach the name. The card shows the repository, the project’s account and GitHub’s reason. Choose **Open Settings** to connect or select another account in Git.

You can still try to push. A workspace using a previous account can have different access.

If no connected account can see a project’s GitHub repository, the hub can’t link it. Check the address and connect an account with access.

Roundhouse hides the warning when the provider is set to use the machine’s login. If you change the setting on Local, the warning follows the setting immediately. Running workspaces keep their login until they restart.

![Push blocked and the project’s GitHub account in the workspace details](../../spec/screens/push-refused.png)

For a GitHub App, the warning names the bot. Choose **Install on GitHub** to give it access to more repositories under its owner. For another owner’s repository, choose a different account. If someone uninstalled the app, install and connect it again.

![Workspace details with Install on GitHub for a GitHub App](../../spec/screens/push-refused-app.png)

Without an account, the warning asks you to connect one.

## Changing a login

Change **Default account** in **Git** or **Account** in the project’s **Credentials** settings. Roundhouse saves your choice immediately. Changing the hub default affects only projects that follow it.

New workspaces use the new login. Running workspaces keep their current login until they restart. Reconnecting to a running worker keeps its login too.

To switch running workspaces right away, click **Apply now** below the setting. The count beside it shows how many would switch. If none would switch, the action stays hidden.

Check for agents in the middle of a commit, push or pull request before switching. A process that’s already running keeps its environment. Open a new terminal if the old one still uses the previous login.

Renewing a login updates workspaces using it. Disconnecting an account blocks access for those workspaces.

## Which to choose

- **Your own repositories:** sign in.
- **Repositories you don't own, such as open source:** sign in.
- **Whoever `gh` on this Mac is logged in as, with nothing new to approve:** `gh`'s login.
- **A few repositories, or an organization that hasn't approved Roundhouse:** a fine-grained token.
- **Agents' work told apart from yours, in pull requests you can approve:** a GitHub App.
- **An organization's repositories, as the organization's bot:** a GitHub App, made under it.
- To keep using your own Git configuration on **Local**, leave **GitHub** set to **Machine login** under **Local → Credentials**.
