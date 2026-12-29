# Credentials

**Use the identity chosen for the operation.** If its login is unavailable, refuse the operation and explain why. Never silently switch accounts or use the machine's login as a fallback.

## Choosing an identity

- **A new chat uses its agent's default or, if none is set, the machine's login.** [Automatic](../../crates/hub/src/logins/tests/placing.rs) lets the hub choose an eligible account. Antigravity uses the machine's login.
- **A chat keeps its assigned account when the default changes.** Disconnecting it [blocks the next launch](../../crates/hub/src/hub/logins/tests/first_launches.rs). An agent already running may still have access. The person can reconnect the account or move the chat.
- **The hub reads a workspace's pull request as [the project's GitHub account](../decisions/project-github-account.md).** Providers declare whether workers use project accounts or the machine's login. [Local](../decisions/local-project-github.md) uses the machine's login by default. A running worker [keeps its assignment across reconnects](../../crates/hub/src/store/worker_logins.rs).
- **Where the hub supplies the GitHub login, an unavailable account [blocks GitHub access](../../crates/hub/src/github_logins/default_credential.rs).** Other work can continue. On every provider, [refuse to use a worker](../../crates/hub/src/worker_link/following/credential.rs) that can't apply the requested login or enforce the block. This includes [base image builds](../../crates/hub/src/hub/base_images/tests.rs).

## Limiting access

**Give each component only the access it needs, for as long as it needs it.** Prefer short-lived credentials. Keep signing keys and refresh tokens with the component that issues or renews access. An agent with full access on the same machine may be able to read the same files.

- Providers keep their infrastructure credentials. The hub sends workspace credentials [directly to the worker](../decisions/workers-dial-the-hub.md).
- Only the hub holds a connected [Codex account's refresh token](../decisions/codex-credential-command.md) or a [GitHub App's signing key](../guide/concepts/who-agents-are-on-github.md). Workers receive access tokens.
- A worker receives only [its project's MCP connections](../../crates/hub/src/worker_link/following/tool_servers.rs). It keeps their keys and access tokens in memory. The hub sends them again on reconnect.

## Storing secrets

**Keep secrets out of worktrees, command lines, [logs](observability.md) and the database.** Agents can read the worktree. Database backups would keep disconnected logins. Hubs and workers use private files, [one per login on the hub](../../crates/hub/src/login_files/locked.rs).

- **Repository addresses.** The [worker strips credentials](../../crates/worker/src/git/repo_url/reading.rs) before reporting an address. [`RepoUrl`](../../crates/protocol/src/model/repo/url.rs) rejects addresses that still contain them.
- **MCP server URLs.** Keep and display the full query because it can select tools. [Warn if it looks like a key](../../apps/desktop/src/settings/page/tool_servers/dialog.rs). Every connected app can see it.
- **Database exceptions.** The hub can store a [chat's local tools token](../../crates/hub/src/store/tools/tool_rows.rs) and a [single-use worker ticket](../../crates/hub/src/incoming/workers/tickets.rs) so they survive a restart. [Admission consumes the ticket and records the worker's key atomically](../../crates/hub/src/store/instances/instance_rows.rs).

## Admitting devices

**A [paired device](../decisions/clients-dial-the-hub.md) has the same authority as a local client**, including updating the hub and pairing other devices. Pair with a [single-use code](../../crates/hub/src/remote/codes.rs). Authenticate each connection by key. [Revocation](../../crates/hub/src/hub/in_memory_tests.rs) closes existing connections and refuses new ones.

**Apps keep their private keys only in the [system credential store](../decisions/device-key-in-the-system-store.md).** A failed read [must never create a replacement identity](../../crates/device-key/src/tests.rs). The [CLI](../../crates/local-hub/src/client_keys.rs) keeps its key in a private file outside the hub's data directory.
