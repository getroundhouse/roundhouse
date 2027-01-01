# Who owns each piece of state

**Each fact has one owner, and every other copy is a cache.** Decide who owns the state before choosing where to change the code.

## Owners

- **The hub records what clients must agree on**, including after a restart. Personal state such as [drafts](../../crates/hub/src/store/drafts/draft_rows.rs) and [read positions](../../crates/hub/src/store/reading/read_marks.rs) follows the person across devices.
- **A worker owns the processes it runs** and the [contents of its terminals](../decisions/worker-holds-the-only-terminal.md).
- **A client owns what's specific to its device**, such as the [last workspace it opened](../../crates/client-core/src/this_device/preferences.rs) and the scroll position. It can cache what the hub sends.
- **Outside systems own theirs.** The hub can cache a pull request's status, but GitHub decides it.
- **Key state by what it describes.** Push access belongs to a repository, which may be one of several in a project.
- **Unknown is different from absent or zero.** Say so, and never record a guess.

**Strongly prefer having the hub send shared facts directly**, even if that means changing the protocol. A client can derive what to display from complete inputs using a shared definition. Never reconstruct shared facts from a partial view. The hub [sends pending approvals](../../crates/protocol/src/client/window.rs) because an answer can be outside the loaded rows.

## Conditional writes

**If a change depends on what the caller read, use a conditional write.** The owner checks the condition and writes atomically. A separate check leaves time for another writer to act.

- **Saving an edit.** Send the revision the edit was based on, as [`SaveWorkspaceScripts`](../../crates/protocol/src/client/machines.rs) does. [Match both ID and revision](../../crates/hub/src/store/repos/rows.rs) or [return a conflict](../../crates/hub/src/hub/workspace_scripts.rs). Automatically retrying with a newer revision would overwrite the intervening edit.
- **Marking a chat read.** Send how far the person read. The [hub advances the position only if it's behind](../../crates/hub/src/store/reading/read_marks.rs), so a late update from a phone can't undo progress on the desktop.

## Make state transitions explicit

**Which facts can change independently?** A [chat can be closed](../../crates/hub/src/hub/chats/chat_calls.rs) while its agent is still running. Model those transitions separately. Combine their current states to decide what can happen next and what to show.

**Derive a value when its owner has the inputs and the rule is simple.** Keep state that records a choice or history, such as the revision an edit began on. If removing a field would couple independent parts or force callers to reconstruct the past, keep it.

Use these questions to reason about an operation's transitions.

1. What states are possible, and how can we tell which one applies when an outcome is unknown?
2. Who owns that state?
3. In each state, which inputs cause a transition, which leave it unchanged and which are refused? Include late and repeated events.
4. For each allowed transition, what is the next state, what must change together and what work can start?
5. What survives a restart, and what must the owner learn again before acting?

**Name the evidence for each transition.** A task ending, a lock becoming available or a call returning proves only what its contract guarantees. For example, a worker can acknowledge a request to shut down while its agents are still running.

**Announce completion only when callers can act on it.** Once the hub reports that [setup failed](../../crates/hub/src/hub/workspaces/tests/setup.rs), a person can immediately ask to run it again. The hub mustn't refuse because it still considers the previous attempt active.

## Saving data

**Replace shared files atomically.** Even if the writer crashes, readers should see [the complete old file or the complete new one](../../crates/private-files/src/replacing.rs).

**Preserve people's work when a build can't read it.** Treating an unreadable draft as empty could overwrite it. A [device preference](../../crates/client-core/src/this_device/preferences.rs) such as the last open workspace can fall back to a default. If an explicit [setting](../../apps/desktop/src/settings/app_settings.rs) fails to save, tell the person.

## The database

- **Refuse unsupported schemas.** [`migrate_through`](../../crates/hub/src/store/schema/migration.rs) leaves a newer schema untouched, as it does one from before the **floor**, the oldest release the hub updates from.
- **Back up the database before migrating**, since the previous build can't open the result. If the copy fails, the hub doesn't start.
- **Say how far a slow migration has got.** People [wait for it](../decisions/hub-answers-while-it-starts.md) before they can use the hub. One that reads a table that grows with every chat runs as a [`Walk`](../../crates/hub/src/store/schema/migration.rs), which reports its progress.
- **Only migrations read old database formats.** Convert what can be recovered once. Messages from older peers follow the [protocol version rules](versions.md).
