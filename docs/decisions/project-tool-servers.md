# Each project has its own MCP connections

**Status:** Decided.
**First recorded:** 2026-12-09, in #3541.

Choose a project before adding an MCP server. Every workspace in that project gets its tools, including workspaces created later. A browser sign-in finishes for the project that started it, even if the person switches projects.

The [hub](hub-holds-tool-servers.md) keeps a separate server record for each connection, with one name, one URL and at most one key or sign-in. Each project lists its server IDs. Editing, signing in again or removing a server affects only the connection chosen.

Two projects can both have a server called Linear at the same URL and use different accounts. Within one project the names have to differ as agents see them, including after punctuation and spaces are replaced. Settings checks the name against that project's list. The hub checks again when it saves.

The hub sends each workspace's worker only the servers its project has. A worker that asks about another project's server gets the same answer as for a server the hub doesn't have. This limits direct access through MCP. A chat can still ask another project's chat to do something.

## Updating a hub

The migration deletes all servers marked for every project, even on a hub with one project. Startup removes credential files no remaining server uses. The person adds each service again where they want it. The migration keeps servers assigned to individual projects.

Older hubs can include global servers in a project's list without identifying them. The hub now tells clients when its servers can be managed by project. Without that signal Settings shows an update notice and disables changes. Chats can still show what their agents have.

The hub refuses old requests to add, check, save or sign in to a new global server. Project adds and sign-ins use distinct request variants. An older hub could ignore a new field on a global request and give every project the credential.

## Alternatives

- **Keep global connections.** An edit from one project could change another project's account. The storage model still allows global servers, should we decide to offer them later.
- **Copy each global connection into every project.** This would distribute credentials without anyone choosing which projects need them.
- **Share a server definition or sign-in across projects.** A rename, removal or expired sign-in could affect projects the person isn't looking at. Separate connections cost another setup and sign-in for each project.
- **Require unique names across the hub.** Someone with two clients couldn't use the short name Linear in both projects.
