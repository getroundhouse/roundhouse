# Each project chooses one GitHub account

**Status:** Implemented. [GitHub access on Local](local-project-github.md) replaces the restriction to machine credentials on Local.
**First recorded:** 2026-12-15.

The hub holds the connected GitHub accounts and a default. A project follows that default unless it selects another connected account. Two projects can use different accounts on the same machine provider. Changing providers leaves the project's choice intact.

The hub uses the project's account to read pull requests, check permissions and answer GitHub requests from the project's MCP tools. Where Roundhouse supplies credentials, it uses the same account for base image builds and workspaces.

The hub shares what it learns about a pull request. GitHub can tell one account that a private pull request is missing while showing it to another. The hub keeps access results, outstanding requests and retry times separate by account. A project that switches accounts loses the previous account's access warning.

The provider declares whether workers use the machine's credentials or receive credentials from Roundhouse. Adding or editing a provider requires no GitHub choice. Local uses the hub computer's Git configuration, SSH key and `gh` login. Its read-only diagnostics help explain differences between the machine's login and the project's account.

Running workspaces keep their login until they restart unless the person chooses **Apply now**. Reconnecting to a running worker preserves that choice.

This replaces [the hub-wide choice of GitHub identity](github-on-provisioned-machines.md). Previously the hub read pull requests as its default account. A saved provider setting determined whether Roundhouse supplies that account to workers or leaves GitHub to the machine.

## Chosen over

- **One account for the whole hub.** Different projects can require access to different organizations' private repositories.
- **An account per provider.** Moving a workspace to another provider could change who pushes its commits. Projects sharing the provider would have to agree on an account.
- **Separate accounts for the hub and agents within a project.** An agent could see different pull request information through the hub's tools and through `gh`. We found no workflow that needed a second account for the same project.

## What it costs

A project that builds an image from several private repositories needs an account that can clone them all. A check made with the project's account can only establish that account's access. Local may push as a different user.

When the hub imports a provider, it ignores the retired `set_up_github` setting. A provider that accepts project credentials can receive them even if the old configuration disabled them.
