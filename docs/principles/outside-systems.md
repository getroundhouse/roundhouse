# Outside systems and their credentials

**One module per outside system owns its flags, wire format and retries.** The hub decides when to call it and [what to keep](observations.md). The `github`, `tool-sign-in` and `tool-server-http` crates depend on `protocol` and no hub crate. Sign-in checks and the worker's proxy share `tool-server-http` so checks send the same requests agents do.

Release hub locks before calling out. After taking the lock again, check that the answer still applies. A token renewal must never restore a disconnected account.

## Reading GitHub

**Route every GitHub read through one hub module.** Callers specify what they need, its maximum age and the urgency. The module returns a cached answer, joins a read in progress or batches requests for the same token. A chip and the pull request bar can then share one answer.

Cache each part of an answer (a facet) with its read time. Key issues and pull requests by repository and number, a branch's pull requests by repository and branch name, and checks by commit. A new commit starts with unknown checks.

Always fetch the cheap summary. Fetch checks, reviews, stack or comments only when the caller needs fresher data. GitHub charges by list size.

*Not built:* only chip reads join a read in progress. The bar, waits, agents and background jobs still query separately and fetch pull request facets together. The cache keeps only the last commit's checks per pull request and no comments.

**Background work must never delay a person or exhaust their quota.** Agent and background reads leave the last fifth of a login's hourly allowance for other uses. Reads a person is waiting on can use it all.

## Credentials

**Local uses the machine's logins unless the person chooses ones the hub manages.** By default, agents there act as the person's terminal does. Workspaces on other providers get logins from the hub, unless the provider says to use the machine's. *Not built:* hub logins for Antigravity.

**If the chosen login is unavailable, block the operation and explain why.** Keep the selection. Never fall back to another account, including the machine's login. This covers GitHub, agent defaults and individual chats. *Unconfirmed.*

Keep secrets for the hub and outside systems out of the database, worktree and command line. Migration backups would retain revoked logins. Agents and git can read the worktree.

- Hubs and workers use files only their user can read. The hub keeps GitHub logins in `github-logins/` and tool server credentials in `tool-servers/`. Workers hold tool server credentials only in memory. The hub resends them on connection.
- Apps keep device keys in the system credential store. The CLI keeps its key in a user-only file outside the hub's data directory.
- Providers keep the credentials for running instances. The hub never stores them.
- The worker strips credentials from repository addresses before storing, sending or logging them. The hub rejects addresses that still contain credentials.

### Exceptions

- A token that only distinguishes Roundhouse processes on one machine can be a database row. Keep it off the command line. Claude gets its session token through a `--mcp-config` file in the worker's state directory.
- Keep and display the full tool server URL because its query can select tools. Warn when it appears to contain a key.
