# Outside systems

## Integration boundaries

**Keep each outside system's commands, wire format and rules for safe retries in one place.** Callers decide what they need and what to do with the result. The [hub's sign-in checks](../../crates/tool-sign-in/src/checking/calls.rs) and the [worker's MCP proxy](../../crates/worker/src/tools/proxy/upstream.rs) share `tool-server-http` so a connection is tested the same way agents use it.

**Keep a slow call from blocking unrelated work.** Release shared state locks before calling out. The hub can [serialize reads of one workspace's pull request](../../crates/hub/src/hub/pull_requests/reading.rs) while other workspaces proceed.

**Check that the answer still applies when committing it.** Use a [conditional write](state.md#conditional-writes). The hub [discards a token renewal](../../crates/hub/src/github_logins/renewals.rs) if the person disconnected the account or signed in again while GitHub was answering.

## Coordinating reads

**Keep [subscriptions](protocol.md#subscriptions) independent and coordinate outside reads in the hub.** Callers specify the facts they need, the maximum age and the urgency. The hub can reuse a cached reading, [join a compatible read in progress](../../crates/hub/src/hub/github_reads/reading.rs) or [batch reads using the same GitHub token](../decisions/github-batched-graphql.md).

**Reuse a reading only when it answers the caller's question.** The pull request bar can [show the last reading when GitHub fails](../../crates/hub/src/hub/pull_requests/tests/reading.rs). An agent that just pushed needs a reading taken after the push or an error, even if the previous reading is only a second old.

**[Cache each part of an answer](../../crates/hub/src/github_cache/kept.rs) with what it describes and when it was read.** Branch rules belong to the branch. Checks belong to the commit they tested. A new commit starts with [unknown checks](../../crates/hub/src/github_cache/tests.rs). Fetch expensive details only when needed.

A chip can [reuse the summary read for the bar](../../crates/hub/src/hub/github_reads/tests/reads.rs). *Not built:* The two can still start separate reads of the same summary. Full pull request reads still fetch checks, history and stack together.

**Give people priority over background work.** Keep a person from waiting behind unrelated refreshes. [Agent requests, polling and refreshes after a turn](../../crates/hub/src/hub/pull_requests/reading.rs) leave part of GitHub's hourly limit for the person and other tools that share it. [A read a person is waiting for can use the reserve](../../crates/hub/src/hub/pull_requests/polling/tests.rs).

See [credentials](credentials.md) for logins and [what the hub keeps](what-the-hub-keeps.md) for observations.
