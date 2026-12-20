# What a hub serves

## The four kinds

Each kind has a rule for ordering updates and recovering a client's copy. Ask the owner before introducing a fifth kind.

| Kind | What the hub serves | How the client catches up |
|---|---|---|
| [Event](events.md) | An entry in a session's durable log | Read from the next `seq` or `place` |
| [Record](records.md) | Current state the hub owns | List again and compare revisions |
| [Observation](observations.md) | What the hub last learned from another owner | As for records |
| [Live snapshot](live-snapshots.md) | What a running process shows now | Replace the whole snapshot, then apply changes in order |

See [state ownership](state.md) and [client synchronization](sync.md).

## How a client gets it

**Subscribe to what stays on screen.** Use a request for a one-time read or a change. A subscription gives the current state and subsequent changes. On reconnect, subscribe again with the last position reached in each log.

| Level | What it covers |
|---|---|
| Hub | All records except those specific to a session, plus observations needed across workspaces, including line counts and pull request summaries |
| Workspace | Observations for that workspace's pane, including changed files, branches and pull request details |
| Session | Events from the requested position, the live reply, subagents, proposals, how each spoken reply ended and observations such as context usage |
| Terminal | Its screen |
| Issue or pull request | The observation a chip displays |
| Proposal | Its chat, title and standing while a chip is in view, or confirmation that the ID is missing |

The owner decides the levels. Subscribers to the same subject get the same updates, without per-client filters. The level determines delivery only. An observation always uses a revision.

*Not built:* the hub serves only some observations. [`ObservationKey::level`](../../crates/protocol/src/model/observation/kinds.rs) lists which ones and at what level.

## What the hub keeps current

**One subscriber keeps the data current for everyone.** Start the work when the first client follows a subject and stop when the last leaves or disconnects. Clients don't poll. A phone following the hub sees line counts change while a desktop follows the workspace.

Following a workspace never starts a worker. Until something else starts it, the hub serves the last worktree reading.

For unfollowed subjects, refresh on evidence of a change. A turn ending triggers a read of workspace changes. Unchanged pull requests get progressively less frequent reads.
