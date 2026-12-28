# Keeping a client's copy in sync

## Every kind

A client orders events by `seq` and replaces records and observations by revision. Compare each item independently, discarding duplicates and stale copies. [Live snapshots](live-snapshots.md) recover by replacement.

The hub reads a list and its revision in one transaction. An item missing from that list is gone unless a newer notice supplied it. Removals have revisions too. On reconnect the first list for each level replaces the old copy outright, even if the hub's counter went backwards.

## IDs

Each ID has one allocator. Use it only within its scope.

| ID | Allocator | Unique within |
|---|---|---|
| Repository, session, comment, child worktree, wait, proposal | Hub, UUID | All hubs |
| Workspace | Client, UUID, for one a person creates. Its hub refuses one that any workspace has. Hub for the rest | All hubs |
| Instance | Hub, UUID, separate from its workspace's ID | All hubs |
| GitHub account | Hub, UUID. One GitHub user can connect several times | All hubs |
| Terminal | Client, UUID | All hubs |
| Device | Client, the key it dials as | All hubs |
| Terminal row number and numbering | Worker | Terminal |
| `seq`, run | Hub | Session |
| Place | Hub | Main agent's events or one subagent's events within a session |
| Revision | Hub | Hub |
| `client_msg_id` | Client | Session |
| Attachment | Client or worker for a tool's image, UUID | Session |
| Ask key | Worker, UUID or agent's tool call ID | Session |
| Message, tool use, approval | Agent | Session |
| `client_request_id`, GitHub sign-in | Client | Hub |
| Tool server | Client, UUID. Agents use a name derived by the protocol | Hub |
| Subscription | Client | Connection |
| Agent account | Adapter, stable across builds for the login. Hub for a login it holds with no identity | Agent kind, whose name prefixes the ID |
| GitHub user | GitHub, immutable number. Usernames can change | GitHub |
| GitHub App, installation | GitHub, number. Key the app record by number and the installation account by app and target user or organization | GitHub |

**Show a workspace before its hub records it only under an ID the hub said it takes.** An older hub ignores the client's choice, so wait for its record.

**Keep identity stable across transitions.** The transcript builds element IDs in one place. A pending prompt keeps its `client_msg_id` when recorded. A streamed block keeps its message ID and index. For items first identified at recording, use `seq` and position within the event.

## In a client

**`client-core` maintains each hub's copy.** It holds the records, a window of each open session and rows near each open terminal's viewport. It subscribes, fetches and recovers, reconnecting through the app's connector.

- Apply a reply's record before returning to the view. Ignore reply lists for synchronization. Only a feed list establishes which records disappeared.
- Coalesce unseen updates so slow views get the latest state. Give each frame one immutable version of a session's log.
- Views keep device state such as selection and scroll position by ID across reconnects. `client-core` keeps terminal state by row number. If rows were renumbered, start at the bottom with no selection.
- Send a view's request only after catching up on the hub's records. Until then fail immediately, as when disconnected. Unsent text persists separately on the hub regardless of connection state. *Unconfirmed.*
